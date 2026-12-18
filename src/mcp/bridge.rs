use std::io::{BufRead, Write};

use serde_json::Value;

use super::protocol::{extract_request_id, JsonRpcResponse, SERVER_ERROR};
use super::server::read_token_for_port;

/// Extract the TCP port from a local MCP URL like `http://127.0.0.1:3847/mcp`.
fn parse_port_from_url(url: &str) -> Option<u16> {
    let after_scheme = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = after_scheme.split('/').next().unwrap_or("");
    let port_str = if let Some(rest) = authority.strip_prefix('[') {
        rest.split_once("]:").map(|(_, p)| p)
    } else {
        authority.rsplit_once(':').map(|(_, p)| p)
    }?;
    port_str.parse::<u16>().ok()
}

fn write_json_line<W: Write>(writer: &mut W, payload: &str) -> Result<(), String> {
    writer
        .write_all(payload.as_bytes())
        .map_err(|e| format!("Bridge write failed: {}", e))?;
    writer
        .write_all(b"\n")
        .map_err(|e| format!("Bridge newline write failed: {}", e))?;
    writer
        .flush()
        .map_err(|e| format!("Bridge flush failed: {}", e))
}

fn emit_server_error<W: Write>(
    writer: &mut W,
    id: Value,
    message: String,
) -> Result<(), String> {
    let err = JsonRpcResponse::error(id, SERVER_ERROR, message, None);
    let serialized = serde_json::to_string(&err)
        .map_err(|e| format!("Failed serializing bridge error response: {}", e))?;
    write_json_line(writer, &serialized)
}

fn extract_sse_data_lines(body: &str) -> Vec<String> {
    let mut payloads = Vec::new();
    let mut data_buf = Vec::new();

    for raw_line in body.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            if !data_buf.is_empty() {
                payloads.push(data_buf.join("\n"));
                data_buf.clear();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("data:") {
            data_buf.push(rest.trim_start().to_string());
        }
    }
    if !data_buf.is_empty() {
        payloads.push(data_buf.join("\n"));
    }
    payloads
}

pub fn run_bridge_loop<R: BufRead, W: Write>(
    mut reader: R,
    mut writer: W,
    target_url: &str,
) -> Result<(), String> {
    let agent = ureq::Agent::new();
    let target_port = parse_port_from_url(target_url);
    let mut auth_token: Option<String> = target_port.and_then(read_token_for_port);
    let mut session_id: Option<String> = None;
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = reader
            .read_line(&mut line)
            .map_err(|e| format!("Bridge stdin read error: {}", e))?;
        if bytes_read == 0 {
            break;
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let request_id = extract_request_id(trimmed);

        if auth_token.is_none() {
            auth_token = target_port.and_then(read_token_for_port);
        }

        let send_once = |token: Option<&str>, sid: Option<&str>| {
            let mut req = agent
                .post(target_url)
                .set("Content-Type", "application/json")
                .set("Accept", "application/json, text/event-stream");
            if let Some(t) = token {
                req = req.set("Authorization", &format!("Bearer {}", t));
            }
            if let Some(s) = sid {
                req = req.set("Mcp-Session-Id", s);
            }
            req.send_string(trimmed)
        };

        let mut result = send_once(auth_token.as_deref(), session_id.as_deref());
        // If Pivxel was restarted, re-read the fresh session token and retry once.
        if matches!(&result, Err(ureq::Error::Status(401, _))) {
            if let Some(fresh) = target_port.and_then(read_token_for_port) {
                if auth_token.as_deref() != Some(fresh.as_str()) {
                    auth_token = Some(fresh);
                    session_id = None;
                    result = send_once(auth_token.as_deref(), None);
                }
            }
        }

        match result {
            Ok(resp) => {
                if let Some(sid) = resp.header("Mcp-Session-Id") {
                    let s = sid.trim();
                    if !s.is_empty() {
                        session_id = Some(s.to_string());
                    }
                }
                let status = resp.status();
                if status == 202 || status == 204 {
                    continue;
                }
                let is_sse = resp
                    .header("Content-Type")
                    .map(|ct| ct.to_ascii_lowercase().contains("text/event-stream"))
                    .unwrap_or(false);
                let body = resp
                    .into_string()
                    .map_err(|e| format!("Bridge failed reading HTTP response body: {}", e))?;
                let body_trimmed = body.trim();
                if body_trimmed.is_empty() {
                    continue;
                }
                if is_sse {
                    for event_data in extract_sse_data_lines(body_trimmed) {
                        let ev = event_data.trim();
                        if !ev.is_empty() {
                            if let Ok(val) = serde_json::from_str::<Value>(ev) {
                                let single_line = serde_json::to_string(&val)
                                    .map_err(|e| format!("Bridge JSON encode failed: {}", e))?;
                                write_json_line(&mut writer, &single_line)?;
                            }
                        }
                    }
                } else {
                    let single_line = match serde_json::from_str::<Value>(body_trimmed) {
                        Ok(val) => serde_json::to_string(&val)
                            .map_err(|e| format!("Bridge JSON encode failed: {}", e))?,
                        Err(_) => body_trimmed.to_string(),
                    };
                    write_json_line(&mut writer, &single_line)?;
                }
            }
            Err(ureq::Error::Status(code, resp)) => {
                let err_body = resp.into_string().unwrap_or_default();
                let err_trimmed = err_body.trim();
                eprintln!(
                    "Pivxel MCP bridge HTTP {} from {}: {}",
                    code, target_url, err_trimmed
                );

                if let Ok(val) = serde_json::from_str::<Value>(err_trimmed) {
                    if val.get("jsonrpc").is_some() && val.get("error").is_some() {
                        let single_line = serde_json::to_string(&val)
                            .map_err(|e| format!("Bridge JSON encode failed: {}", e))?;
                        write_json_line(&mut writer, &single_line)?;
                        continue;
                    }
                }

                if let Some(id) = request_id {
                    let msg = if err_trimmed.is_empty() {
                        format!("MCP server at {} returned HTTP {}", target_url, code)
                    } else {
                        format!(
                            "MCP server at {} returned HTTP {}: {}",
                            target_url, code, err_trimmed
                        )
                    };
                    emit_server_error(&mut writer, id, msg)?;
                }
            }
            Err(ureq::Error::Transport(err)) => {
                eprintln!(
                    "Pivxel MCP bridge transport error connecting to {}: {}",
                    target_url, err
                );
                if let Some(id) = request_id {
                    let msg = format!(
                        "Pivxel GUI is not running or unreachable at {} ({})",
                        target_url, err
                    );
                    emit_server_error(&mut writer, id, msg)?;
                }
            }
        }
    }

    Ok(())
}

pub fn run_mcp_bridge(target_url: &str) -> Result<(), String> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let reader = stdin.lock();
    let writer = stdout.lock();
    run_bridge_loop(reader, writer, target_url)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use crate::canvas::{RepaintCallback, StudioState};
    use crate::mcp::server::start_http_server;

    use super::*;

    #[test]
    fn bridge_forwards_to_http_server_and_handles_transport_error() {
        let state = crate::mcp::DocRegistry::new_shared(StudioState::new_shared());
        let repaint: RepaintCallback = Arc::new(|| {});
        let mut handle = start_http_server(
            "127.0.0.1:0".parse().unwrap(),
            state.clone(),
            repaint,
        )
        .unwrap();
        let target_url = format!("http://127.0.0.1:{}/mcp", handle.port);

        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"set_pixels\",\"arguments\":{\"pixels\":[{\"x\":1,\"y\":2,\"hex\":\"#FF0000\"}]}}}\n"
        );
        let mut output = Vec::new();
        run_bridge_loop(Cursor::new(input.as_bytes()), &mut output, &target_url).unwrap();

        let text = String::from_utf8(output).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let r1: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(r1["id"], 1);
        let r2: Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(r2["id"], 2);
        assert_eq!(r2["result"]["isError"], false);

        handle.shutdown();

        // After shutdown, transport error emits -32000 for requests with id (including id: null)
        // and emits nothing for notifications.
        let unreachable_input = concat!(
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"}\n"
        );
        let mut err_output = Vec::new();
        run_bridge_loop(
            Cursor::new(unreachable_input.as_bytes()),
            &mut err_output,
            &target_url,
        )
        .unwrap();
        let err_text = String::from_utf8(err_output).unwrap();
        let err_lines: Vec<&str> = err_text.lines().collect();
        assert_eq!(err_lines.len(), 2);

        let e1: Value = serde_json::from_str(err_lines[0]).unwrap();
        assert_eq!(e1["id"], Value::Null);
        assert_eq!(e1["error"]["code"], -32000);

        let e2: Value = serde_json::from_str(err_lines[1]).unwrap();
        assert_eq!(e2["id"], 9);
        assert_eq!(e2["error"]["code"], -32000);
    }
}

use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::convert::Infallible;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use tokio_stream::wrappers::UnboundedReceiverStream;
use tokio_stream::Stream;

use crate::canvas::{RepaintCallback, SharedStudioState};

use super::handlers::{handle_jsonrpc_value, handle_raw_json};
use super::protocol::{JsonRpcResponse, PARSE_ERROR};

const MCP_SESSION_HEADER: &str = "mcp-session-id";

/// Path where the running GUI stores its per-session MCP Bearer token for `port`.
pub fn token_file_path(port: u16) -> Option<PathBuf> {
    crate::project::config_dir().map(|d| d.join(format!("mcp-token-{}", port)))
}

/// Read the current per-session Bearer token for a local Pivxel instance on `port`.
pub fn read_token_for_port(port: u16) -> Option<String> {
    let path = token_file_path(port)?;
    let raw = std::fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn generate_auth_token() -> String {
    // Mix OS-seeded RandomState instances to produce a 128-bit hex token.
    let mut out = String::with_capacity(32);
    for i in 0u64..2 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

fn write_token_file(port: u16, token: &str) {
    if let Some(path) = token_file_path(port) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, token);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

fn remove_token_file(port: u16) {
    if let Some(path) = token_file_path(port) {
        let _ = std::fs::remove_file(path);
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.trim();
    let name = if let Some(rest) = h.strip_prefix('[') {
        match rest.split_once(']') {
            Some((v6, after)) if after.is_empty() || after.starts_with(':') => v6,
            _ => return false,
        }
    } else {
        h.split_once(':').map(|(n, _)| n).unwrap_or(h)
    };
    name.eq_ignore_ascii_case("127.0.0.1")
        || name.eq_ignore_ascii_case("localhost")
        || name == "::1"
}

/// Defend the local MCP server against browser CSRF, `no-cors` text/plain
/// requests, DNS rebinding, and unauthorized local callers.
fn check_request_security(
    headers: &HeaderMap,
    app: &HttpServerState,
    require_json: bool,
) -> Result<(), Response> {
    // 1. Block cross-origin browser requests (browsers always attach Origin).
    if headers.contains_key(header::ORIGIN) {
        return Err((
            StatusCode::FORBIDDEN,
            "Cross-origin browser requests are not allowed",
        )
            .into_response());
    }
    if let Some(sfs) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        if !sfs.eq_ignore_ascii_case("none") {
            return Err((
                StatusCode::FORBIDDEN,
                "Browser fetch requests are not allowed",
            )
                .into_response());
        }
    }

    // 2. Block DNS rebinding: Host must be loopback (127.0.0.1 / localhost / [::1]).
    if let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        if !is_loopback_host(host) {
            return Err((StatusCode::FORBIDDEN, "Invalid Host header").into_response());
        }
    }

    // 3. Require application/json on POSTs (blocks no-cors text/plain requests).
    if require_json {
        let is_json = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|ct| {
                let media = ct.split(';').next().unwrap_or("").trim();
                media.eq_ignore_ascii_case("application/json")
            })
            .unwrap_or(false);
        if !is_json {
            return Err((
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "Content-Type must be application/json",
            )
                .into_response());
        }
    }

    // 4. Require per-session Bearer token (auto-read by `pivxel --mcp-bridge`).
    let provided = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or("");
    if !constant_time_eq(provided.as_bytes(), app.auth_token.as_bytes()) {
        return Err((
            StatusCode::UNAUTHORIZED,
            "Missing or invalid MCP Bearer token",
        )
            .into_response());
    }

    Ok(())
}

type SseSender = mpsc::UnboundedSender<Result<Event, Infallible>>;
type SseSessions = Arc<Mutex<HashMap<String, SseSender>>>;

pub fn run_stdio_loop<R: BufRead, W: Write>(
    mut reader: R,
    mut writer: W,
    state: SharedStudioState,
    repaint: Option<RepaintCallback>,
) -> Result<(), String> {
    let mut line = String::new();
    loop {
        line.clear();
        let bytes_read = reader
            .read_line(&mut line)
            .map_err(|e| format!("Failed reading stdio line: {}", e))?;
        if bytes_read == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(resp) = handle_raw_json(trimmed, &state, repaint.as_ref()) {
            let serialized = serde_json::to_string(&resp)
                .map_err(|e| format!("Failed serializing JSON-RPC response: {}", e))?;
            writer
                .write_all(serialized.as_bytes())
                .map_err(|e| format!("Failed writing stdio response: {}", e))?;
            writer
                .write_all(b"\n")
                .map_err(|e| format!("Failed writing newline: {}", e))?;
            writer
                .flush()
                .map_err(|e| format!("Failed flushing stdio writer: {}", e))?;
        }
    }
    Ok(())
}

pub fn run_stdio_server(state: SharedStudioState) -> Result<(), String> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let reader = stdin.lock();
    let writer = stdout.lock();
    run_stdio_loop(reader, writer, state, None)
}

pub struct McpHttpServerHandle {
    pub port: u16,
    pub auth_token: String,
    shutdown_tx: Option<oneshot::Sender<()>>,
    thread_handle: Option<std::thread::JoinHandle<()>>,
}

impl McpHttpServerHandle {
    pub fn shutdown(&mut self) {
        remove_token_file(self.port);
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.thread_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for McpHttpServerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Clone)]
struct HttpServerState {
    studio: SharedStudioState,
    repaint: RepaintCallback,
    port: u16,
    auth_token: Arc<String>,
    sse_sessions: SseSessions,
    next_session_id: Arc<AtomicU64>,
}

impl HttpServerState {
    fn allocate_session_id(&self) -> String {
        let id = self.next_session_id.fetch_add(1, Ordering::Relaxed);
        format!("pivxel-{}", id)
    }
}

struct SseSessionStream {
    inner: UnboundedReceiverStream<Result<Event, Infallible>>,
    session_id: Option<String>,
    sessions: Option<SseSessions>,
    _keep_tx: Option<SseSender>,
}

impl Stream for SseSessionStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.inner).poll_next(cx)
    }
}

impl Drop for SseSessionStream {
    fn drop(&mut self) {
        if let (Some(id), Some(sessions)) = (self.session_id.take(), self.sessions.take()) {
            if let Ok(mut guard) = sessions.lock() {
                guard.remove(&id);
            }
        }
    }
}

pub fn start_http_server(
    bind_addr: SocketAddr,
    state: SharedStudioState,
    repaint: RepaintCallback,
) -> Result<McpHttpServerHandle, String> {
    let std_listener = std::net::TcpListener::bind(bind_addr)
        .map_err(|e| format!("Failed to bind MCP HTTP server on {}: {}", bind_addr, e))?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| format!("Failed setting non-blocking listener: {}", e))?;
    let port = std_listener
        .local_addr()
        .map_err(|e| format!("Failed reading bound local_addr: {}", e))?
        .port();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("Failed building Tokio runtime: {}", e))?;

    let tokio_listener = {
        let _guard = rt.enter();
        tokio::net::TcpListener::from_std(std_listener)
            .map_err(|e| format!("Failed registering TcpListener with Tokio: {}", e))?
    };

    let auth_token = generate_auth_token();
    write_token_file(port, &auth_token);

    let app_state = HttpServerState {
        studio: state,
        repaint,
        port,
        auth_token: Arc::new(auth_token.clone()),
        sse_sessions: Arc::new(Mutex::new(HashMap::new())),
        next_session_id: Arc::new(AtomicU64::new(1)),
    };

    let app = Router::new()
        .route("/health", get(health_handler))
        .route(
            "/mcp",
            post(post_mcp_handler)
                .get(get_mcp_handler)
                .delete(delete_mcp_handler),
        )
        .route("/", post(post_mcp_handler))
        .route("/sse", get(get_sse_handler))
        .route("/message", post(post_message_handler))
        .with_state(app_state);

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let thread_handle = std::thread::Builder::new()
        .name("pivxel-mcp-http".to_string())
        .spawn(move || {
            rt.block_on(async move {
                let server = axum::serve(tokio_listener, app);
                tokio::select! {
                    res = server => {
                        if let Err(e) = res {
                            eprintln!("Pivxel MCP HTTP server error: {}", e);
                        }
                    }
                    _ = shutdown_rx => {}
                }
            });
            rt.shutdown_timeout(Duration::from_millis(100));
        })
        .map_err(|e| format!("Failed spawning MCP HTTP server thread: {}", e))?;

    Ok(McpHttpServerHandle {
        port,
        auth_token,
        shutdown_tx: Some(shutdown_tx),
        thread_handle: Some(thread_handle),
    })
}

async fn health_handler(State(app): State<HttpServerState>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "app": "pivxel",
        "port": app.port
    }))
}

fn resolve_session_id(headers: &HeaderMap, app: &HttpServerState) -> String {
    headers
        .get(MCP_SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| app.allocate_session_id())
}

fn with_session_header(mut resp: Response, session_id: &str) -> Response {
    if let Ok(val) = HeaderValue::from_str(session_id) {
        resp.headers_mut().insert(MCP_SESSION_HEADER, val);
    }
    resp
}

async fn post_mcp_handler(
    State(app): State<HttpServerState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) = check_request_security(&headers, &app, true) {
        return resp;
    }
    let session_id = resolve_session_id(&headers, &app);

    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            let err = JsonRpcResponse::error(
                Value::Null,
                PARSE_ERROR,
                format!("Parse error: {}", e),
                None,
            );
            return with_session_header((StatusCode::OK, Json(err)).into_response(), &session_id);
        }
    };

    match handle_jsonrpc_value(parsed, &app.studio, Some(&app.repaint)) {
        Some(resp_val) => with_session_header(
            (StatusCode::OK, Json(resp_val)).into_response(),
            &session_id,
        ),
        None => with_session_header(StatusCode::ACCEPTED.into_response(), &session_id),
    }
}

async fn get_mcp_handler(State(app): State<HttpServerState>, headers: HeaderMap) -> Response {
    if let Err(resp) = check_request_security(&headers, &app, false) {
        return resp;
    }
    let session_id = resolve_session_id(&headers, &app);
    let (tx, rx) = mpsc::unbounded_channel::<Result<Event, Infallible>>();
    let stream = SseSessionStream {
        inner: UnboundedReceiverStream::new(rx),
        session_id: None,
        sessions: None,
        _keep_tx: Some(tx),
    };
    let sse = Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    );
    let mut resp = sse.into_response();
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache"),
    );
    with_session_header(resp, &session_id)
}

async fn delete_mcp_handler(State(app): State<HttpServerState>, headers: HeaderMap) -> Response {
    if let Err(resp) = check_request_security(&headers, &app, false) {
        return resp;
    }
    if let Some(sid) = headers
        .get(MCP_SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        if let Ok(mut guard) = app.sse_sessions.lock() {
            guard.remove(sid.trim());
        }
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn get_sse_handler(State(app): State<HttpServerState>, headers: HeaderMap) -> Response {
    if let Err(resp) = check_request_security(&headers, &app, false) {
        return resp;
    }
    let session_id = app.allocate_session_id();
    let (tx, rx) = mpsc::unbounded_channel::<Result<Event, Infallible>>();

    let endpoint_uri = format!("/message?sessionId={}", session_id);
    let _ = tx.send(Ok(Event::default().event("endpoint").data(endpoint_uri)));

    if let Ok(mut guard) = app.sse_sessions.lock() {
        guard.insert(session_id.clone(), tx);
    }

    let stream = SseSessionStream {
        inner: UnboundedReceiverStream::new(rx),
        session_id: Some(session_id),
        sessions: Some(app.sse_sessions.clone()),
        _keep_tx: None,
    };

    let sse = Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    );
    let mut resp = sse.into_response();
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache"),
    );
    resp
}

#[derive(Deserialize)]
struct MessageQuery {
    #[serde(rename = "sessionId")]
    session_id: Option<String>,
}

async fn post_message_handler(
    State(app): State<HttpServerState>,
    headers: HeaderMap,
    Query(query): Query<MessageQuery>,
    body: Bytes,
) -> Response {
    if let Err(resp) = check_request_security(&headers, &app, true) {
        return resp;
    }
    let parsed_or_err = serde_json::from_slice::<Value>(&body).map_err(|e| {
        serde_json::to_value(JsonRpcResponse::error(
            Value::Null,
            PARSE_ERROR,
            format!("Parse error: {}", e),
            None,
        ))
        .unwrap_or(Value::Null)
    });

    if let Some(sid) = query.session_id {
        let sender = {
            let guard = match app.sse_sessions.lock() {
                Ok(g) => g,
                Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            };
            guard.get(&sid).cloned()
        };

        let Some(tx) = sender else {
            return StatusCode::NOT_FOUND.into_response();
        };

        let response_opt = match parsed_or_err {
            Ok(val) => handle_jsonrpc_value(val, &app.studio, Some(&app.repaint)),
            Err(err_val) => Some(err_val),
        };

        if let Some(resp_val) = response_opt {
            let payload = match serde_json::to_string(&resp_val) {
                Ok(s) => s,
                Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            };
            if tx
                .send(Ok(Event::default().event("message").data(payload)))
                .is_err()
            {
                if let Ok(mut guard) = app.sse_sessions.lock() {
                    guard.remove(&sid);
                }
                return StatusCode::NOT_FOUND.into_response();
            }
        }

        return StatusCode::ACCEPTED.into_response();
    }

    match parsed_or_err {
        Ok(val) => match handle_jsonrpc_value(val, &app.studio, Some(&app.repaint)) {
            Some(resp_val) => (StatusCode::OK, Json(resp_val)).into_response(),
            None => StatusCode::ACCEPTED.into_response(),
        },
        Err(err_val) => (StatusCode::OK, Json(err_val)).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Cursor};
    use std::sync::Arc;

    use crate::canvas::StudioState;

    use super::*;

    #[test]
    fn stdio_loop_handles_requests_and_skips_notifications() {
        let state = StudioState::new_shared();
        let input = concat!(
            "\n",
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"tools/call\",\"params\":{\"name\":\"create_canvas\",\"arguments\":{\"width\":4,\"height\":4}}}\n"
        );
        let mut output = Vec::new();
        run_stdio_loop(Cursor::new(input.as_bytes()), &mut output, state.clone(), None).unwrap();

        let text = String::from_utf8(output).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);

        let r1: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(r1["id"], 1);
        assert_eq!(r1["result"], json!({}));

        let r2: Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(r2["id"], Value::Null);
        assert_eq!(r2["result"]["isError"], false);
        assert_eq!(state.lock().unwrap().doc.width, 4);
    }

    #[test]
    fn http_and_legacy_sse_endpoints_work() {
        let state = StudioState::new_shared();
        let repaint: RepaintCallback = Arc::new(|| {});
        let mut handle = start_http_server(
            "127.0.0.1:0".parse().unwrap(),
            state.clone(),
            repaint,
        )
        .unwrap();
        assert_ne!(handle.port, 0);

        let base = format!("http://127.0.0.1:{}", handle.port);
        let auth = format!("Bearer {}", handle.auth_token);
        let agent = ureq::Agent::new();

        // Security checks: reject missing auth, browser Origin, bad Host, and text/plain POST.
        let unauth = agent
            .post(&format!("{}/mcp", base))
            .set("Content-Type", "application/json")
            .send_string(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
        assert!(matches!(unauth, Err(ureq::Error::Status(401, _))));

        let csrf = agent
            .post(&format!("{}/mcp", base))
            .set("Content-Type", "application/json")
            .set("Authorization", &auth)
            .set("Origin", "https://evil.example")
            .send_string(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
        assert!(matches!(csrf, Err(ureq::Error::Status(403, _))));

        let rebind = agent
            .post(&format!("{}/mcp", base))
            .set("Content-Type", "application/json")
            .set("Authorization", &auth)
            .set("Host", "evil.example")
            .send_string(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
        assert!(matches!(rebind, Err(ureq::Error::Status(403, _))));

        let plain = agent
            .post(&format!("{}/mcp", base))
            .set("Content-Type", "text/plain")
            .set("Authorization", &auth)
            .send_string(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
        assert!(matches!(plain, Err(ureq::Error::Status(415, _))));

        // GET /health
        let health: Value = agent
            .get(&format!("{}/health", base))
            .call()
            .unwrap()
            .into_json()
            .unwrap();
        assert_eq!(health["status"], "ok");
        assert_eq!(health["port"], handle.port);

        // POST /mcp notification -> 202
        let notif_resp = agent
            .post(&format!("{}/mcp", base))
            .set("Content-Type", "application/json")
            .set("Authorization", &auth)
            .send_string(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .unwrap();
        assert_eq!(notif_resp.status(), 202);
        let sid = notif_resp.header("Mcp-Session-Id").unwrap().to_string();

        // POST /mcp request -> 200
        let init_resp: Value = agent
            .post(&format!("{}/mcp", base))
            .set("Content-Type", "application/json")
            .set("Authorization", &auth)
            .set("Mcp-Session-Id", &sid)
            .send_string(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#)
            .unwrap()
            .into_json()
            .unwrap();
        assert_eq!(init_resp["result"]["protocolVersion"], "2024-11-05");

        // Legacy GET /sse -> endpoint event + POST /message -> SSE message event
        let sse_resp = agent
            .get(&format!("{}/sse", base))
            .set("Authorization", &auth)
            .call()
            .unwrap();
        assert_eq!(sse_resp.status(), 200);
        let mut reader = BufReader::new(sse_resp.into_reader());
        let mut line = String::new();
        let mut endpoint_path = String::new();
        for _ in 0..10 {
            line.clear();
            if reader.read_line(&mut line).unwrap() == 0 {
                break;
            }
            if let Some(rest) = line.strip_prefix("data:") {
                let candidate = rest.trim();
                if candidate.starts_with("/message?sessionId=") {
                    endpoint_path = candidate.to_string();
                    break;
                }
            }
        }
        assert!(endpoint_path.starts_with("/message?sessionId="));

        let msg_post = agent
            .post(&format!("{}{}", base, endpoint_path))
            .set("Content-Type", "application/json")
            .set("Authorization", &auth)
            .send_string(r#"{"jsonrpc":"2.0","id":77,"method":"ping"}"#)
            .unwrap();
        assert_eq!(msg_post.status(), 202);

        let mut sse_json = String::new();
        for _ in 0..10 {
            line.clear();
            if reader.read_line(&mut line).unwrap() == 0 {
                break;
            }
            if let Some(rest) = line.strip_prefix("data:") {
                let candidate = rest.trim();
                if candidate.starts_with('{') {
                    sse_json = candidate.to_string();
                    break;
                }
            }
        }
        let sse_val: Value = serde_json::from_str(&sse_json).unwrap();
        assert_eq!(sse_val["id"], 77);
        assert_eq!(sse_val["result"], json!({}));

        // Unknown sessionId -> 404
        let missing = agent
            .post(&format!("{}/message?sessionId=does-not-exist", base))
            .set("Content-Type", "application/json")
            .set("Authorization", &auth)
            .send_string(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
        assert!(matches!(missing, Err(ureq::Error::Status(404, _))));

        // DELETE /mcp -> 204
        let del = agent
            .delete(&format!("{}/mcp", base))
            .set("Authorization", &auth)
            .set("Mcp-Session-Id", &sid)
            .call()
            .unwrap();
        assert_eq!(del.status(), 204);

        drop(reader);
        handle.shutdown();
    }
}

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::path::Path;

use crate::canvas::{
    parse_hex_color, RepaintCallback, RgbaColor, SharedStudioState, MAX_CANVAS_SIZE,
    MIN_CANVAS_SIZE,
};
use crate::export::export_frame_png_file;

use super::registry::{DocRegistry, AUTO_DOC, MAIN_DOC};

use super::protocol::{
    parse_single_request, JsonRpcResponse, INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND,
    PARSE_ERROR,
};

const MAX_ROWS_PIXEL_COUNT: usize = 4096;

#[derive(Serialize)]
pub(super) struct ToolCallContent {
    #[serde(rename = "type")]
    pub(super) kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) data: Option<String>,
    #[serde(rename = "mimeType", skip_serializing_if = "Option::is_none")]
    pub(super) mime_type: Option<String>,
}

impl ToolCallContent {
    pub(super) fn text(text: String) -> Self {
        Self { kind: "text", text: Some(text), data: None, mime_type: None }
    }
    pub(super) fn png(base64: String) -> Self {
        Self { kind: "image", text: None, data: Some(base64), mime_type: Some("image/png".into()) }
    }
}

#[derive(Serialize)]
pub(super) struct ToolCallResult {
    pub(super) content: Vec<ToolCallContent>,
    #[serde(rename = "isError")]
    pub(super) is_error: bool,
}

#[derive(Serialize)]
struct LayerInfo {
    index: usize,
    name: String,
    visible: bool,
    active: bool,
    opacity: f64,
    blend_mode: &'static str,
}

#[derive(Serialize)]
struct LayerPixels {
    name: String,
    visible: bool,
    non_transparent_pixels: Vec<PixelEntry>,
}

#[derive(Serialize)]
struct PixelEntry {
    x: u32,
    y: u32,
    hex: String,
}

#[derive(Serialize)]
struct CanvasStateOutput {
    width: u32,
    height: u32,
    active_frame: usize,
    frame_count: usize,
    fps: u32,
    /// Per frame: how long it shows (its own duration or 1/FPS).
    frame_durations_ms: Vec<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tags: Vec<Value>,
    active_layer: String,
    revision: u64,
    layers: Vec<LayerInfo>,
    palette: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    non_transparent_pixels: Option<Vec<PixelEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rows: Option<Vec<Vec<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer_pixels: Option<Vec<LayerPixels>>,
}

#[derive(Clone, Debug)]
pub struct McpCallOutcome {
    pub response: Option<Value>,
    pub mutated: bool,
}

pub fn tool_definitions() -> Value {
    let mut tools = base_tool_definitions();
    if let Value::Array(list) = &mut tools {
        list.extend(super::art::definitions());
        list.extend(super::tiles::definitions());
        list.extend(super::anim::definitions());
        list.extend(super::sprite_ops::definitions());
        list.extend(super::select::definitions());
        list.extend(super::sheets::definitions());
        list.extend(super::render::definitions());
        list.extend(super::text::definitions());
        for tool in list.iter_mut() {
            add_doc_property(tool);
        }
        list.extend(document_tool_definitions());
    }
    tools
}

const DOC_DESCRIPTION: &str =
    "Name of an agent document from create_canvas; omit to use the main window canvas.";

/// Give a tool's input schema the optional `doc` argument.
fn add_doc_property(tool: &mut Value) {
    let is_create = tool.get("name").and_then(|n| n.as_str()) == Some("create_canvas");
    let Some(schema) = tool.get_mut("inputSchema").and_then(|v| v.as_object_mut()) else {
        return;
    };
    let props = schema.entry("properties").or_insert_with(|| json!({}));
    if let Some(props) = props.as_object_mut() {
        let description = if is_create {
            "Name for a new agent document (created, or re-created if it exists). Use \"auto\" for a unique name like doc-1; the reply includes the name to pass as doc in later calls. Omit to use the main window canvas."
        } else {
            DOC_DESCRIPTION
        };
        props.entry("doc").or_insert_with(|| json!({ "type": "string", "description": description }));
    }
}

fn document_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "list_documents",
            "description": "List open agent documents (name, width, height, revision, last tool) plus the main window canvas.",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        }),
        json!({
            "name": "close_document",
            "description": "Close and discard a named agent document made by create_canvas.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "doc": { "type": "string", "description": "Name of the agent document to close." }
                },
                "required": ["doc"]
            }
        }),
    ]
}

fn base_tool_definitions() -> Value {
    json!([
        {
            "name": "create_canvas",
            "description": "Initialize a new pixel canvas or resize the existing canvas while preserving top-left pixels.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "width": {
                        "type": "integer",
                        "minimum": MIN_CANVAS_SIZE,
                        "maximum": MAX_CANVAS_SIZE,
                        "description": "Canvas width in pixels (1..=512)"
                    },
                    "height": {
                        "type": "integer",
                        "minimum": MIN_CANVAS_SIZE,
                        "maximum": MAX_CANVAS_SIZE,
                        "description": "Canvas height in pixels (1..=512)"
                    },
                    "bg_color": {
                        "type": "string",
                        "default": "transparent",
                        "description": "Background hex color (#RGB, #RGBA, #RRGGBB, #RRGGBBAA) or 'transparent'"
                    },
                    "preserve_existing": {
                        "type": "boolean",
                        "default": false,
                        "description": "When true, resizes existing frames/layers instead of creating a blank canvas"
                    }
                },
                "required": ["width", "height"]
            }
        },
        {
            "name": "set_pixels",
            "description": "Set exact pixel colors on the active frame's active layer in a single undo step.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pixels": {
                        "type": "array",
                        "description": "List of pixels to set",
                        "items": {
                            "type": "object",
                            "properties": {
                                "x": { "type": "integer" },
                                "y": { "type": "integer" },
                                "hex": { "type": "string" }
                            },
                            "required": ["x", "y", "hex"]
                        }
                    }
                },
                "required": ["pixels"]
            }
        },
        {
            "name": "fill_rect",
            "description": "Fill an axis-aligned rectangle on the active frame's active layer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "w": { "type": "integer", "minimum": 0 },
                    "h": { "type": "integer", "minimum": 0 },
                    "hex": { "type": "string" }
                },
                "required": ["x", "y", "w", "h", "hex"]
            }
        },
        {
            "name": "flood_fill",
            "description": "Flood-fill a 4-connected region starting at (x, y) on the active frame's active layer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "hex": { "type": "string" }
                },
                "required": ["x", "y", "hex"]
            }
        },
        {
            "name": "set_palette",
            "description": "Replace the active color palette with a list of hex colors.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "colors": {
                        "type": "array",
                        "minItems": 1,
                        "items": { "type": "string" }
                    }
                },
                "required": ["colors"]
            }
        },
        {
            "name": "manage_layer",
            "description": "Create, select, duplicate, reorder (move_up/move_down), toggle visibility, show, hide, or delete a layer across all frames.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["create", "select", "duplicate", "move_up", "move_down", "toggle_visibility", "show", "hide", "delete"],
                        "description": "Layer action to perform"
                    },
                    "name": {
                        "type": "string",
                        "description": "Target layer name"
                    }
                },
                "required": ["action", "name"]
            }
        },
        {
            "name": "add_frame",
            "description": "Add a blank frame after the active frame and select it.",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        },
        {
            "name": "duplicate_frame",
            "description": "Duplicate the active frame and select the copy.",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        },
        {
            "name": "delete_frame",
            "description": "Delete the active frame; refuses to delete the last frame.",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        },
        {
            "name": "select_frame",
            "description": "Select a frame by zero-based index.",
            "inputSchema": {
                "type": "object",
                "properties": { "index": { "type": "integer", "minimum": 0 } },
                "required": ["index"]
            }
        },
        {
            "name": "set_fps",
            "description": "Set animation playback speed from 1 to 24 FPS.",
            "inputSchema": {
                "type": "object",
                "properties": { "fps": { "type": "integer", "minimum": 1, "maximum": 24 } },
                "required": ["fps"]
            }
        },
        {
            "name": "undo",
            "description": "Undo the most recent editable document mutation.",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        },
        {
            "name": "redo",
            "description": "Redo the most recently undone document mutation.",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        },
        {
            "name": "export_png",
            "description": "Export the active or selected frame as a lossless nearest-neighbor PNG file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "frame_index": { "type": "integer", "minimum": 0 },
                    "scale": { "type": "integer", "minimum": 1, "maximum": 8 }
                },
                "required": ["path"]
            }
        },
        {
            "name": "export_sprite_sheet",
            "description": "Export animation frames as a lossless nearest-neighbor PNG sprite sheet: all frames, or only one tag's. json=true also writes <name>.json next to it (frame rects, durations, tags; Aseprite array format, which most engine importers read).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "scale": { "type": "integer", "minimum": 1, "maximum": 8 },
                    "columns": { "type": "integer", "minimum": 1 },
                    "tag": { "type": "string", "description": "Only this tag's frames" },
                    "json": { "type": "boolean", "default": false }
                },
                "required": ["path"]
            }
        },
        {
            "name": "save_project",
            "description": "Save the editable canvas, layers, frames, palette, and FPS as a Pivxel JSON project.",
            "inputSchema": { "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] }
        },
        {
            "name": "load_project",
            "description": "Open a Pivxel project (.pivxel/.json), a PNG, or an Aseprite file (.aseprite/.ase: layers, frames, durations, tags and palette) and replace the current document.",
            "inputSchema": { "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] }
        },
        {
            "name": "get_canvas_state",
            "description": "Inspect canvas dimensions, frames, layers, palette, and composited active-frame pixel data.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "include_pixels": {
                        "type": "boolean",
                        "default": true,
                        "description": "Whether to include composited non_transparent_pixels and rows"
                    },
                    "frame_index": { "type": "integer", "minimum": 0 },
                    "include_layer_pixels": { "type": "boolean", "default": false }
                },
                "required": []
            }
        }
    ])
}

pub fn handle_raw_json(
    raw: &str,
    reg: &DocRegistry,
    repaint: Option<&RepaintCallback>,
) -> Option<Value> {
    let val: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(e) => {
            let err = JsonRpcResponse::error(
                Value::Null,
                PARSE_ERROR,
                format!("Parse error: {}", e),
                None,
            );
            return Some(serde_json::to_value(err).unwrap_or(Value::Null));
        }
    };
    handle_jsonrpc_value(val, reg, repaint)
}

pub fn handle_jsonrpc_value(
    value: Value,
    reg: &DocRegistry,
    repaint: Option<&RepaintCallback>,
) -> Option<Value> {
    handle_jsonrpc_value_with_outcome(value, reg, repaint).response
}

pub fn handle_jsonrpc_value_with_outcome(
    value: Value,
    reg: &DocRegistry,
    repaint: Option<&RepaintCallback>,
) -> McpCallOutcome {
    match value {
        Value::Array(items) => {
            if items.is_empty() {
                let err = JsonRpcResponse::error(
                    Value::Null,
                    INVALID_REQUEST,
                    "Invalid Request: empty batch",
                    None,
                );
                return McpCallOutcome {
                    response: Some(serde_json::to_value(err).unwrap_or(Value::Null)),
                    mutated: false,
                };
            }
            let mut responses = Vec::new();
            let mut any_mutated = false;
            for item in items {
                let outcome = handle_single_value(item, reg, repaint);
                if outcome.mutated {
                    any_mutated = true;
                }
                if let Some(resp) = outcome.response {
                    responses.push(resp);
                }
            }
            let response = if responses.is_empty() {
                None
            } else {
                Some(Value::Array(responses))
            };
            McpCallOutcome {
                response,
                mutated: any_mutated,
            }
        }
        other => handle_single_value(other, reg, repaint),
    }
}

fn handle_single_value(
    value: Value,
    reg: &DocRegistry,
    repaint: Option<&RepaintCallback>,
) -> McpCallOutcome {
    let req = match parse_single_request(value) {
        Ok(r) => r,
        Err(err_resp) => {
            return McpCallOutcome {
                response: Some(serde_json::to_value(err_resp).unwrap_or(Value::Null)),
                mutated: false,
            };
        }
    };

    let is_notification = req.id.is_none();
    let reply_id = req.id.unwrap_or(Value::Null);

    let (resp_result, mutated): (Result<Value, (i64, String)>, bool) = match req.method.as_str() {
        "initialize" => (Ok(handle_initialize(req.params.as_ref())), false),
        "ping" => (Ok(json!({})), false),
        "notifications/initialized" | "notifications/cancelled" => (Ok(Value::Null), false),
        "tools/list" => (Ok(json!({ "tools": tool_definitions() })), false),
        "tools/call" => match handle_tools_call(req.params.as_ref(), reg) {
            Ok((tool_res, did_mutate)) => {
                if did_mutate {
                    if let Some(cb) = repaint {
                        cb();
                    }
                }
                (
                    serde_json::to_value(tool_res).map_err(|e| (INVALID_PARAMS, e.to_string())),
                    did_mutate,
                )
            }
            Err(err) => (Err(err), false),
        },
        other => (
            Err((METHOD_NOT_FOUND, format!("Method not found: {}", other))),
            false,
        ),
    };

    if is_notification {
        return McpCallOutcome {
            response: None,
            mutated,
        };
    }

    let json_resp = match resp_result {
        Ok(result) => JsonRpcResponse::success(reply_id, result),
        Err((code, msg)) => JsonRpcResponse::error(reply_id, code, msg, None),
    };

    McpCallOutcome {
        response: Some(serde_json::to_value(json_resp).unwrap_or(Value::Null)),
        mutated,
    }
}

fn handle_initialize(params: Option<&Value>) -> Value {
    let requested = params
        .and_then(|v| v.as_object())
        .and_then(|m| m.get("protocolVersion"))
        .and_then(|v| v.as_str());

    let protocol_version = match requested {
        Some("2024-11-05") => "2024-11-05",
        Some(v) if v.starts_with("2025-") => v,
        _ => "2025-03-26",
    };

    json!({
        "protocolVersion": protocol_version,
        "capabilities": {
            "tools": {
                "listChanged": false
            }
        },
        "serverInfo": {
            "name": "pivxel",
            "version": env!("CARGO_PKG_VERSION")
        }
    })
}

pub(super) fn tool_ok(text: String) -> ToolCallResult {
    ToolCallResult {
        content: vec![ToolCallContent::text(text)],
        is_error: false,
    }
}

pub(super) fn tool_err(text: String) -> ToolCallResult {
    ToolCallResult {
        content: vec![ToolCallContent::text(text)],
        is_error: true,
    }
}

pub(super) fn req_i64(args: &Map<String, Value>, key: &str) -> Result<i64, (i64, String)> {
    let val = args
        .get(key)
        .ok_or_else(|| (INVALID_PARAMS, format!("Missing required parameter '{}'", key)))?;
    val.as_i64().ok_or_else(|| {
        (
            INVALID_PARAMS,
            format!("Parameter '{}' must be an integer", key),
        )
    })
}

pub(super) fn req_i32(args: &Map<String, Value>, key: &str) -> Result<i32, (i64, String)> {
    let v = req_i64(args, key)?;
    i32::try_from(v).map_err(|_| {
        (
            INVALID_PARAMS,
            format!("Parameter '{}' is out of 32-bit signed integer range", key),
        )
    })
}

pub(super) fn req_non_negative_u32(args: &Map<String, Value>, key: &str) -> Result<u32, (i64, String)> {
    let v = req_i64(args, key)?;
    if v < 0 || v > u32::MAX as i64 {
        return Err((
            INVALID_PARAMS,
            format!(
                "Parameter '{}' must be a non-negative 32-bit integer (got {})",
                key, v
            ),
        ));
    }
    Ok(v as u32)
}

pub(super) fn req_str<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, (i64, String)> {
    let val = args
        .get(key)
        .ok_or_else(|| (INVALID_PARAMS, format!("Missing required parameter '{}'", key)))?;
    val.as_str().ok_or_else(|| {
        (
            INVALID_PARAMS,
            format!("Parameter '{}' must be a string", key),
        )
    })
}

pub(super) fn opt_bool(args: &Map<String, Value>, key: &str, default: bool) -> Result<bool, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err((
            INVALID_PARAMS,
            format!("Parameter '{}' must be a boolean", key),
        )),
    }
}

/// Run one MCP tool directly (used by Lua mods). A tool's text reply comes back
/// as parsed JSON when it is JSON, otherwise as a string; images are left out.
/// Tool errors and bad arguments come back as `Err` with the message.
/// Mods always work on the state they are given; `doc` is ignored.
pub fn run_tool(name: &str, args: Map<String, Value>, state: &SharedStudioState) -> Result<Value, String> {
    let (result, _) = dispatch_tool(name, &args, state).map_err(|(_, msg)| msg)?;
    let texts: Vec<String> = result.content.into_iter().filter_map(|c| c.text).collect();
    let text = texts.join("\n");
    if result.is_error {
        return Err(text);
    }
    Ok(serde_json::from_str::<Value>(&text).unwrap_or(Value::String(text)))
}

/// The optional `doc` argument: None when absent or null.
fn opt_doc(args: &Map<String, Value>) -> Result<Option<&str>, (i64, String)> {
    match args.get("doc") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err((INVALID_PARAMS, "Parameter 'doc' must be a string".to_string())),
    }
}

fn handle_tools_call(
    params: Option<&Value>,
    reg: &DocRegistry,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let params_obj = params
        .and_then(|v| v.as_object())
        .ok_or_else(|| (INVALID_PARAMS, "tools/call params must be an object".to_string()))?;

    let tool_name = params_obj
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| (INVALID_PARAMS, "Missing or invalid tool 'name'".to_string()))?;

    let empty_map = Map::new();
    let args = match params_obj.get("arguments") {
        None | Some(Value::Null) => &empty_map,
        Some(Value::Object(map)) => map,
        Some(_) => {
            return Err((
                INVALID_PARAMS,
                "Tool 'arguments' must be an object".to_string(),
            ));
        }
    };

    match tool_name {
        "list_documents" => return Ok(call_list_documents(reg)),
        "close_document" => return call_close_document(args, reg),
        _ => {}
    }

    let doc = opt_doc(args)?;
    if tool_name == "create_canvas" {
        if let Some(name) = doc.filter(|d| *d != MAIN_DOC) {
            return call_create_canvas_doc(args, reg, name);
        }
    }
    let state = match reg.resolve(doc) {
        Ok(s) => s,
        Err(msg) => return Ok((tool_err(msg), false)),
    };
    dispatch_tool(tool_name, args, &state)
}

fn dispatch_tool(
    tool_name: &str,
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    match tool_name {
        "create_canvas" => call_create_canvas(args, state, None),
        "set_pixels" => call_set_pixels(args, state),
        "fill_rect" => call_fill_rect(args, state),
        "flood_fill" => call_flood_fill(args, state),
        "set_palette" => call_set_palette(args, state),
        "manage_layer" => call_manage_layer(args, state),
        "add_frame" => call_add_frame(args, state),
        "duplicate_frame" => call_duplicate_frame(args, state),
        "delete_frame" => call_delete_frame(args, state),
        "select_frame" => call_select_frame(args, state),
        "set_fps" => call_set_fps(args, state),
        "undo" => call_undo(args, state),
        "redo" => call_redo(args, state),
        "export_png" => call_export_png(args, state),
        "export_sprite_sheet" => call_export_sprite_sheet(args, state),
        "save_project" => call_save_project(args, state),
        "load_project" => call_load_project(args, state),
        "get_canvas_state" => call_get_canvas_state(args, state),
        "set_text" => super::text::dispatch(tool_name, args, state).expect("text tool"),
        "merge_down" | "flatten" | "crop" | "autocrop" | "reverse_frames" => {
            super::sprite_ops::dispatch(tool_name, args, state).expect("sprite_ops tool")
        }
        "select" => super::select::select(args, state),
        other => match super::art::dispatch(other, args, state).or_else(|| super::tiles::dispatch(other, args, state)).or_else(|| super::anim::dispatch(other, args, state)).or_else(|| super::sheets::dispatch(other, args, state)).or_else(|| super::render::dispatch(other, args, state)) {
            Some(result) => result,
            None => Err((INVALID_PARAMS, format!("Unknown tool: {}", other))),
        },
    }
}

fn call_list_documents(reg: &DocRegistry) -> (ToolCallResult, bool) {
    let mut docs = Vec::new();
    for (name, state) in reg.snapshot() {
        let g = state.lock().unwrap_or_else(|e| e.into_inner());
        docs.push(json!({
            "name": name,
            "width": g.doc.width,
            "height": g.doc.height,
            "revision": g.revision,
            "last_tool": g.last_mcp_tool
        }));
    }
    let main = {
        let g = reg.main().lock().unwrap_or_else(|e| e.into_inner());
        json!({
            "width": g.doc.width,
            "height": g.doc.height,
            "revision": g.revision,
            "last_tool": g.last_mcp_tool
        })
    };
    let summary = json!({ "documents": docs, "main": main }).to_string();
    (tool_ok(summary), false)
}

fn call_close_document(
    args: &Map<String, Value>,
    reg: &DocRegistry,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let name = req_str(args, "doc")?;
    if name == MAIN_DOC {
        return Ok((tool_err("The main window canvas cannot be closed".to_string()), false));
    }
    if reg.close(name) {
        Ok((tool_ok(json!({ "closed": name }).to_string()), true))
    } else {
        Ok((tool_err(format!("Unknown document '{}'", name)), false))
    }
}

/// create_canvas with a `doc`: create the named document (or "auto" for a
/// fresh unique name), or re-create an existing one, and report its name.
fn call_create_canvas_doc(
    args: &Map<String, Value>,
    reg: &DocRegistry,
    name: &str,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let (doc_name, state, created) = if name == AUTO_DOC {
        let (n, s) = reg.create_auto();
        (n, s, true)
    } else {
        match reg.get_or_create(name) {
            Ok((s, created)) => (name.to_string(), s, created),
            Err(msg) => return Ok((tool_err(msg), false)),
        }
    };
    let out = call_create_canvas(args, &state, Some(&doc_name));
    let failed = match &out {
        Ok((res, _)) => res.is_error,
        Err(_) => true,
    };
    if failed && created {
        reg.close(&doc_name);
    }
    out
}

fn call_create_canvas(
    args: &Map<String, Value>,
    state: &SharedStudioState,
    doc_name: Option<&str>,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let w = req_non_negative_u32(args, "width")?;
    let h = req_non_negative_u32(args, "height")?;
    let bg_str = match args.get("bg_color") {
        None | Some(Value::Null) => "transparent",
        Some(Value::String(s)) => s.as_str(),
        Some(_) => {
            return Err((
                INVALID_PARAMS,
                "Parameter 'bg_color' must be a string".to_string(),
            ));
        }
    };
    let preserve = opt_bool(args, "preserve_existing", false)?;

    let bg = match parse_hex_color(bg_str) {
        Ok(c) => c,
        Err(e) => return Ok((tool_err(e), false)),
    };

    let mut guard = state
        .lock()
        .map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    match guard.apply_create_canvas(w, h, bg, preserve) {
        Ok(()) => {
            guard.last_mcp_tool = Some("create_canvas".to_string());
            let mut summary = json!({
                "width": w,
                "height": h,
                "bg_color": bg.to_hex(),
                "preserve_existing": preserve
            });
            if let Some(name) = doc_name {
                summary["doc"] = json!(name);
            }
            Ok((tool_ok(summary.to_string()), true))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn call_set_pixels(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let arr = args
        .get("pixels")
        .and_then(|v| v.as_array())
        .ok_or_else(|| (INVALID_PARAMS, "Parameter 'pixels' must be an array".to_string()))?;

    let mut raw_entries: Vec<(i32, i32, &str)> = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let obj = item.as_object().ok_or_else(|| {
            (
                INVALID_PARAMS,
                format!("pixels[{}] must be an object", idx),
            )
        })?;
        let x = req_i32(obj, "x")?;
        let y = req_i32(obj, "y")?;
        let hex = req_str(obj, "hex")?;
        raw_entries.push((x, y, hex));
    }

    // Validate all colors upfront so invalid hex never causes partial mutations.
    let mut parsed: Vec<(i32, i32, RgbaColor)> = Vec::with_capacity(raw_entries.len());
    for (x, y, hex) in raw_entries {
        match parse_hex_color(hex) {
            Ok(color) => parsed.push((x, y, color)),
            Err(e) => return Ok((tool_err(e), false)),
        }
    }

    let mut guard = state
        .lock()
        .map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    let (applied, out_of_bounds) = guard.apply_set_pixels(&parsed);
    let mutated = applied > 0;
    if mutated {
        guard.last_mcp_tool = Some("set_pixels".to_string());
    }
    let summary = json!({
        "applied": applied,
        "out_of_bounds": out_of_bounds
    })
    .to_string();
    Ok((tool_ok(summary), mutated))
}

fn call_fill_rect(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let x = req_i32(args, "x")?;
    let y = req_i32(args, "y")?;
    let w = req_non_negative_u32(args, "w")?;
    let h = req_non_negative_u32(args, "h")?;
    let hex = req_str(args, "hex")?;

    let color = match parse_hex_color(hex) {
        Ok(c) => c,
        Err(e) => return Ok((tool_err(e), false)),
    };

    let mut guard = state
        .lock()
        .map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    let filled = guard.apply_fill_rect(x, y, w, h, color);
    let mutated = filled > 0;
    if mutated {
        guard.last_mcp_tool = Some("fill_rect".to_string());
    }
    let summary = json!({ "filled": filled }).to_string();
    Ok((tool_ok(summary), mutated))
}

fn call_flood_fill(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let x = req_i32(args, "x")?;
    let y = req_i32(args, "y")?;
    let hex = req_str(args, "hex")?;

    let color = match parse_hex_color(hex) {
        Ok(c) => c,
        Err(e) => return Ok((tool_err(e), false)),
    };

    let mut guard = state
        .lock()
        .map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    match guard.apply_flood_fill(x, y, color) {
        Ok(filled) => {
            let mutated = filled > 0;
            if mutated {
                guard.last_mcp_tool = Some("flood_fill".to_string());
            }
            let summary = json!({ "filled": filled }).to_string();
            Ok((tool_ok(summary), mutated))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn call_set_palette(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let arr = args
        .get("colors")
        .and_then(|v| v.as_array())
        .ok_or_else(|| (INVALID_PARAMS, "Parameter 'colors' must be an array".to_string()))?;

    let mut raw_hexes = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let s = item.as_str().ok_or_else(|| {
            (
                INVALID_PARAMS,
                format!("colors[{}] must be a hex string", idx),
            )
        })?;
        raw_hexes.push(s);
    }

    let mut parsed = Vec::with_capacity(raw_hexes.len());
    for hex in raw_hexes {
        match parse_hex_color(hex) {
            Ok(c) => parsed.push(c),
            Err(e) => return Ok((tool_err(e), false)),
        }
    }

    let mut guard = state
        .lock()
        .map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    match guard.apply_set_palette(parsed) {
        Ok(()) => {
            guard.last_mcp_tool = Some("set_palette".to_string());
            let palette_hex: Vec<String> = guard
                .doc
                .palette
                .colors
                .iter()
                .map(|c| c.to_hex())
                .collect();
            let summary = json!({
                "count": palette_hex.len(),
                "palette": palette_hex
            })
            .to_string();
            Ok((tool_ok(summary), true))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn call_manage_layer(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let action = req_str(args, "action")?;
    let name = req_str(args, "name")?;

    let mut guard = state
        .lock()
        .map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    match guard.apply_manage_layer(action, name) {
        Ok(message) => {
            guard.last_mcp_tool = Some("manage_layer".to_string());
            let summary = json!({
                "message": message,
                "active_layer": guard.doc.active_layer_ref().name,
                "layer_count": guard.doc.frames[guard.doc.active_frame].layers.len()
            })
            .to_string();
            Ok((tool_ok(summary), true))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn call_add_frame(
    _args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let mut guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    guard.apply_add_frame();
    guard.last_mcp_tool = Some("add_frame".to_string());
    Ok((tool_ok(json!({"active_frame": guard.doc.active_frame, "frame_count": guard.doc.frames.len()}).to_string()), true))
}

fn call_duplicate_frame(
    _args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let mut guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    guard.apply_duplicate_frame();
    guard.last_mcp_tool = Some("duplicate_frame".to_string());
    Ok((tool_ok(json!({"active_frame": guard.doc.active_frame, "frame_count": guard.doc.frames.len()}).to_string()), true))
}

fn call_delete_frame(
    _args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let mut guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    match guard.apply_delete_frame() {
        Ok(()) => {
            guard.last_mcp_tool = Some("delete_frame".to_string());
            Ok((tool_ok(json!({"active_frame": guard.doc.active_frame, "frame_count": guard.doc.frames.len()}).to_string()), true))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn call_select_frame(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let index = req_non_negative_u32(args, "index")? as usize;
    let mut guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    match guard.apply_select_frame(index) {
        Ok(()) => {
            guard.last_mcp_tool = Some("select_frame".to_string());
            Ok((tool_ok(json!({"active_frame": guard.doc.active_frame}).to_string()), true))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn call_set_fps(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let fps = req_non_negative_u32(args, "fps")?;
    if !(1..=24).contains(&fps) {
        return Ok((tool_err("FPS must be between 1 and 24".to_string()), false));
    }
    let mut guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    guard.apply_set_fps(fps);
    guard.last_mcp_tool = Some("set_fps".to_string());
    Ok((tool_ok(json!({"fps": guard.doc.fps}).to_string()), true))
}

fn call_undo(
    _args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let mut guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    let changed = guard.undo();
    if changed { guard.last_mcp_tool = Some("undo".to_string()); }
    Ok((tool_ok(json!({"changed": changed, "revision": guard.revision}).to_string()), changed))
}

fn call_redo(
    _args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let mut guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    let changed = guard.redo();
    if changed { guard.last_mcp_tool = Some("redo".to_string()); }
    Ok((tool_ok(json!({"changed": changed, "revision": guard.revision}).to_string()), changed))
}

fn call_export_png(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let path = req_str(args, "path")?;
    if path.trim().is_empty() {
        return Ok((tool_err("Export path cannot be empty".to_string()), false));
    }
    let scale = match args.get("scale") {
        None | Some(Value::Null) => 1,
        Some(_) => req_non_negative_u32(args, "scale")?,
    };
    if !(1..=8).contains(&scale) {
        return Ok((tool_err("Scale must be between 1 and 8".to_string()), false));
    }
    let frame_index = match args.get("frame_index") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_non_negative_u32(args, "frame_index")? as usize),
    };
    let guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    let frame = frame_index.unwrap_or(guard.doc.active_frame);
    match export_frame_png_file(&guard.doc, frame, scale, Path::new(path)) {
        Ok(()) => Ok((tool_ok(json!({"path": path, "frame_index": frame, "scale": scale}).to_string()), false)),
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn call_export_sprite_sheet(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let path = req_str(args, "path")?;
    let scale = match args.get("scale") { None | Some(Value::Null) => 1, Some(_) => req_non_negative_u32(args, "scale")? };
    let columns = match args.get("columns") { None | Some(Value::Null) => None, Some(_) => Some(req_non_negative_u32(args, "columns")?) };
    if path.trim().is_empty() || !(1..=8).contains(&scale) || columns == Some(0) {
        return Ok((tool_err("Invalid sprite-sheet path, scale, or columns".to_string()), false));
    }
    let tag = args.get("tag").and_then(|v| v.as_str());
    let with_json = opt_bool(args, "json", false)?;
    let guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    let frames = match crate::export::export_frames(&guard.doc, tag) {
        Ok((sheet, _)) => sheet,
        Err(e) => return Ok((tool_err(e), false)),
    };
    match crate::export::export_sprite_sheet_frames_file(&guard.doc, &frames, scale, columns, Path::new(path), with_json) {
        Ok(json_path) => Ok((tool_ok(json!({
            "path": path,
            "json": json_path.map(|p| p.display().to_string()),
            "tag": tag,
            "scale": scale,
            "columns": columns,
            "frames": frames,
        }).to_string()), false)),
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn call_save_project(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let path = req_str(args, "path")?;
    if path.trim().is_empty() { return Ok((tool_err("Project path cannot be empty".to_string()), false)); }
    let guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    match crate::project::save_project(&guard.doc, Path::new(path)) {
        Ok(()) => Ok((tool_ok(json!({"path": path, "width": guard.doc.width, "height": guard.doc.height, "frames": guard.doc.frames.len(), "format": if crate::project::is_binary_project_path(Path::new(path)) { "pvx" } else { "pivxel" }}).to_string()), false)),
        Err(e) => Ok((tool_err(e), false)),
    }
}

fn call_load_project(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let path = req_str(args, "path")?;
    // .pivxel/.json projects, PNGs and .aseprite/.ase files, validated and normalized.
    let (doc, skipped) = match crate::project::open_any_with_notes(Path::new(path)) {
        Ok(r) => r,
        Err(e) => return Ok((tool_err(e), false)),
    };
    let mut guard = state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    guard.doc = doc;
    guard.doc.active_frame = guard.doc.active_frame.min(guard.doc.frames.len() - 1);
    guard.doc.active_layer = guard.doc.active_layer.min(guard.doc.frames[guard.doc.active_frame].layers.len() - 1);
    guard.doc.fps = guard.doc.fps.clamp(1, 24);
    guard.doc.normalize_tags();
    guard.history.clear();
    guard.revision += 1;
    guard.last_mcp_tool = Some("load_project".to_string());
    Ok((tool_ok(json!({"path": path, "width": guard.doc.width, "height": guard.doc.height, "frames": guard.doc.frames.len(), "tags": guard.doc.tags.len(), "not_imported": skipped}).to_string()), true))
}

fn call_get_canvas_state(
    args: &Map<String, Value>,
    state: &SharedStudioState,
) -> Result<(ToolCallResult, bool), (i64, String)> {
    let include_pixels = opt_bool(args, "include_pixels", true)?;
    let include_layer_pixels = opt_bool(args, "include_layer_pixels", false)?;

    let guard = state
        .lock()
        .map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))?;
    let doc = &guard.doc;
    let frame_idx = match args.get("frame_index") {
        None | Some(Value::Null) => doc.active_frame,
        Some(_) => {
            let idx = req_non_negative_u32(args, "frame_index")? as usize;
            if idx >= doc.frames.len() {
                return Ok((tool_err(format!("Frame index {} out of range (0..{})", idx, doc.frames.len())), false));
            }
            idx
        }
    };

    let layers: Vec<LayerInfo> = doc.frames[frame_idx]
        .layers
        .iter()
        .enumerate()
        .map(|(index, l)| LayerInfo {
            index,
            name: l.name.clone(),
            visible: l.visible,
            active: index == doc.active_layer,
            opacity: l.opacity as f64 / 255.0,
            blend_mode: l.blend.id(),
        })
        .collect();

    let palette: Vec<String> = doc.palette.colors.iter().map(|c| c.to_hex()).collect();

    let (non_transparent_pixels, rows) = if include_pixels {
        let composited = match doc.composite_frame(frame_idx) {
            Ok(px) => px,
            Err(e) => return Ok((tool_err(e), false)),
        };
        let w = doc.width as usize;
        let h = doc.height as usize;

        let mut non_transparent = Vec::new();
        for y in 0..doc.height {
            let row_offset = (y as usize) * w;
            for x in 0..doc.width {
                let c = composited[row_offset + x as usize];
                if c.a > 0 {
                    non_transparent.push(PixelEntry {
                        x,
                        y,
                        hex: c.to_hex(),
                    });
                }
            }
        }

        let rows_opt = if w.saturating_mul(h) <= MAX_ROWS_PIXEL_COUNT {
            let mut all_rows = Vec::with_capacity(h);
            for y in 0..h {
                let row_offset = y * w;
                let row: Vec<String> = composited[row_offset..row_offset + w]
                    .iter()
                    .map(|c| c.to_hex())
                    .collect();
                all_rows.push(row);
            }
            Some(all_rows)
        } else {
            None
        };

        (Some(non_transparent), rows_opt)
    } else {
        (None, None)
    };

    let layer_pixels = if include_layer_pixels {
        let w = doc.width as usize;
        Some(doc.frames[frame_idx].layers.iter().map(|layer| {
            let mut pixels = Vec::new();
            for y in 0..doc.height {
                for x in 0..doc.width {
                    let color = layer.pixels[(y as usize) * w + x as usize];
                    if color.a > 0 {
                        pixels.push(PixelEntry { x, y, hex: color.to_hex() });
                    }
                }
            }
            LayerPixels { name: layer.name.clone(), visible: layer.visible, non_transparent_pixels: pixels }
        }).collect())
    } else {
        None
    };

    let payload = CanvasStateOutput {
        width: doc.width,
        height: doc.height,
        active_frame: frame_idx,
        frame_count: doc.frames.len(),
        fps: doc.fps,
        frame_durations_ms: (0..doc.frames.len()).map(|f| doc.frame_duration_ms(f)).collect(),
        tags: super::anim::tags_json(&guard).as_array().cloned().unwrap_or_default(),
        active_layer: doc.active_layer_ref().name.clone(),
        revision: guard.revision,
        layers,
        palette,
        non_transparent_pixels,
        rows,
        layer_pixels,
    };

    let json_text = serde_json::to_string(&payload)
        .map_err(|e| (INVALID_PARAMS, format!("Serialization error: {}", e)))?;
    Ok((tool_ok(json_text), false))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use crate::canvas::StudioState;

    use super::*;

    fn test_state_and_counter() -> (DocRegistry, Arc<AtomicUsize>, RepaintCallback) {
        let state = DocRegistry::new(StudioState::new_shared());
        let count = Arc::new(AtomicUsize::new(0));
        let counter_clone = count.clone();
        let cb: RepaintCallback = Arc::new(move || {
            counter_clone.fetch_add(1, Ordering::SeqCst);
        });
        (state, count, cb)
    }

    #[test]
    fn jsonrpc_errors_and_notifications() {
        let (state, _, cb) = test_state_and_counter();

        // Parse error (-32700)
        let parse_err = handle_raw_json("{bad json", &state, Some(&cb)).unwrap();
        assert_eq!(parse_err["error"]["code"], -32700);
        assert_eq!(parse_err["id"], Value::Null);

        // Invalid request (-32600)
        let bad_ver = handle_raw_json(
            r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(bad_ver["error"]["code"], -32600);
        assert_eq!(bad_ver["id"], 1);

        // Empty batch (-32600)
        let empty_batch = handle_raw_json("[]", &state, Some(&cb)).unwrap();
        assert_eq!(empty_batch["error"]["code"], -32600);

        // Notification (omitted id) emits None
        let notif = handle_raw_json(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &state,
            Some(&cb),
        );
        assert!(notif.is_none());

        // Explicit id: null MUST receive response with id: null
        let null_id = handle_raw_json(
            r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(null_id["id"], Value::Null);
        assert_eq!(null_id["result"], json!({}));

        // Method not found (-32601)
        let unknown_method = handle_raw_json(
            r#"{"jsonrpc":"2.0","id":9,"method":"unknown/foo"}"#,
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(unknown_method["error"]["code"], -32601);
    }

    #[test]
    fn initialize_version_negotiation_and_tools_list() {
        let (state, _, cb) = test_state_and_counter();

        let v_2024 = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(v_2024["result"]["protocolVersion"], "2024-11-05");

        let v_2025 = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(v_2025["result"]["protocolVersion"], "2025-06-18");

        let v_default = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":3,"method":"initialize","params":{"protocolVersion":"2020-01-01"}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(v_default["result"]["protocolVersion"], "2025-03-26");

        let list = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":4,"method":"tools/list"}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 68);
    }

    #[test]
    fn tools_call_all_seven_and_validation() {
        let (state, repaints, cb) = test_state_and_counter();

        // Unknown tool -> -32602
        let unk = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"nope","arguments":{}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(unk["error"]["code"], -32602);

        // Negative width -> -32602
        let neg_w = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"create_canvas","arguments":{"width":-4,"height":8}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(neg_w["error"]["code"], -32602);

        // Out-of-range dimension (0) -> isError: true
        let zero_w = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"create_canvas","arguments":{"width":0,"height":8}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(zero_w["result"]["isError"], true);
        assert_eq!(repaints.load(Ordering::SeqCst), 0);

        // Valid create_canvas(8, 8)
        let create = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"create_canvas","arguments":{"width":8,"height":8}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(create["result"]["isError"], false);
        assert_eq!(repaints.load(Ordering::SeqCst), 1);

        // set_pixels upfront validation: bad hex in 2nd pixel aborts without mutating 1st
        let bad_px = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"set_pixels","arguments":{"pixels":[{"x":0,"y":0,"hex":"#FF0000"},{"x":1,"y":1,"hex":"NOTHEX"}]}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(bad_px["result"]["isError"], true);
        assert_eq!(state.main().lock().unwrap().doc.get_pixel(0, 0), Some(RgbaColor::TRANSPARENT));

        // set_pixels clipping + applied count
        let ok_px = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"set_pixels","arguments":{"pixels":[{"x":0,"y":0,"hex":"#FF0000"},{"x":-1,"y":0,"hex":"#00FF00"}]}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        let px_summary: Value =
            serde_json::from_str(ok_px["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(px_summary["applied"], 1);
        assert_eq!(px_summary["out_of_bounds"], 1);

        // fill_rect + flood_fill + set_palette + manage_layer
        let rect = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"fill_rect","arguments":{"x":2,"y":2,"w":2,"h":2,"hex":"#0000FF"}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(rect["result"]["isError"], false);

        let flood = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"flood_fill","arguments":{"x":7,"y":7,"hex":"#00FF00"}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(flood["result"]["isError"], false);

        let pal = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"set_palette","arguments":{"colors":["#112233","#AABBCC"]}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(pal["result"]["isError"], false);

        let layer = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"manage_layer","arguments":{"action":"create","name":"Top"}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(layer["result"]["isError"], false);

        // Draw translucent pixel on Top layer and verify compositing in get_canvas_state
        handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"set_pixels","arguments":{"pixels":[{"x":0,"y":0,"hex":"#0000FF80"}]}}}),
            &state,
            Some(&cb),
        );

        let repaints_before_get = repaints.load(Ordering::SeqCst);
        let st = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"get_canvas_state","arguments":{"include_pixels":true}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        assert_eq!(repaints.load(Ordering::SeqCst), repaints_before_get);
        let state_json: Value =
            serde_json::from_str(st["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(state_json["width"], 8);
        assert_eq!(state_json["active_layer"], "Top");
        assert_eq!(state_json["palette"], json!(["#112233", "#AABBCC"]));
        assert!(state_json["rows"].is_array());
        assert!(state_json["non_transparent_pixels"].is_array());

        let st_no_px = handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"get_canvas_state","arguments":{"include_pixels":false}}}),
            &state,
            Some(&cb),
        )
        .unwrap();
        let no_px_json: Value =
            serde_json::from_str(st_no_px["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert!(no_px_json.get("rows").is_none());
        assert!(no_px_json.get("non_transparent_pixels").is_none());
    }

    fn call(reg: &DocRegistry, name: &str, args: Value) -> Value {
        handle_jsonrpc_value(
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}}),
            reg,
            None,
        )
        .unwrap()
    }

    fn text_of(resp: &Value) -> String {
        resp["result"]["content"][0]["text"].as_str().unwrap_or("").to_string()
    }

    #[test]
    fn doc_argument_routes_and_main_is_untouched() {
        let (reg, _, _) = test_state_and_counter();
        let r = call(&reg, "create_canvas", json!({"width": 4, "height": 4, "doc": "a"}));
        assert_eq!(r["result"]["isError"], false);
        assert!(text_of(&r).contains("\"doc\":\"a\""));
        call(&reg, "create_canvas", json!({"width": 6, "height": 6, "doc": "b"}));
        call(&reg, "set_pixels", json!({"doc": "a", "pixels": [{"x":1,"y":1,"hex":"#FF0000"}]}));

        let a = reg.get("a").unwrap();
        assert_eq!(a.lock().unwrap().doc.get_pixel(1, 1), Some(RgbaColor::rgb(255, 0, 0)));
        let b = reg.get("b").unwrap();
        assert_eq!(b.lock().unwrap().doc.width, 6);
        assert_eq!(b.lock().unwrap().doc.get_pixel(1, 1), Some(RgbaColor::TRANSPARENT));
        assert_eq!(reg.main().lock().unwrap().revision, 0);

        // Reads honour doc too.
        let st = call(&reg, "get_canvas_state", json!({"doc": "b", "include_pixels": false}));
        assert!(text_of(&st).contains("\"width\":6"));
    }

    #[test]
    fn missing_doc_is_a_clear_tool_error() {
        let (reg, _, _) = test_state_and_counter();
        let r = call(&reg, "set_pixels", json!({"doc": "ghost", "pixels": []}));
        assert_eq!(r["result"]["isError"], true);
        assert!(text_of(&r).contains("Unknown document 'ghost'"));
        let r = call(&reg, "set_pixels", json!({"doc": 5, "pixels": []}));
        assert_eq!(r["error"]["code"], -32602);
        let r = call(&reg, "create_canvas", json!({"width": 4, "height": 4, "doc": "bad name"}));
        assert_eq!(r["result"]["isError"], true);
        let r = call(&reg, "create_canvas", json!({"width": 0, "height": 4, "doc": "x"}));
        assert!(reg.get("x").is_none() || r["result"]["isError"] == true);
        assert!(reg.get("x").is_none());
    }

    #[test]
    fn no_doc_argument_still_uses_main() {
        let (reg, _, _) = test_state_and_counter();
        let r = call(&reg, "create_canvas", json!({"width": 5, "height": 3}));
        assert!(!text_of(&r).contains("\"doc\""));
        call(&reg, "set_pixels", json!({"pixels": [{"x":0,"y":0,"hex":"#00FF00"}]}));
        assert_eq!(reg.main().lock().unwrap().doc.width, 5);
        assert_eq!(reg.main().lock().unwrap().doc.get_pixel(0, 0), Some(RgbaColor::rgb(0, 255, 0)));
        assert!(reg.is_empty());
    }

    #[test]
    fn auto_list_and_close_documents() {
        let (reg, _, _) = test_state_and_counter();
        let r1 = call(&reg, "create_canvas", json!({"width": 4, "height": 4, "doc": "auto"}));
        let r2 = call(&reg, "create_canvas", json!({"width": 8, "height": 2, "doc": "auto"}));
        let v1: Value = serde_json::from_str(&text_of(&r1)).unwrap();
        let v2: Value = serde_json::from_str(&text_of(&r2)).unwrap();
        assert_eq!(v1["doc"], "doc-1");
        assert_eq!(v2["doc"], "doc-2");

        let list: Value = serde_json::from_str(&text_of(&call(&reg, "list_documents", json!({})))).unwrap();
        let docs = list["documents"].as_array().unwrap();
        assert_eq!(docs.len(), 2);
        assert_eq!(docs[1]["name"], "doc-2");
        assert_eq!(docs[1]["width"], 8);
        assert_eq!(docs[0]["last_tool"], "create_canvas");

        let c = call(&reg, "close_document", json!({"doc": "doc-1"}));
        assert_eq!(c["result"]["isError"], false);
        let again = call(&reg, "close_document", json!({"doc": "doc-1"}));
        assert_eq!(again["result"]["isError"], true);
        assert_eq!(reg.len(), 1);
        let main = call(&reg, "close_document", json!({"doc": "main"}));
        assert_eq!(main["result"]["isError"], true);
    }

    #[test]
    fn every_tool_schema_has_doc() {
        for tool in tool_definitions().as_array().unwrap() {
            let name = tool["name"].as_str().unwrap();
            if name == "list_documents" {
                continue;
            }
            assert!(
                tool["inputSchema"]["properties"]["doc"].is_object(),
                "tool {} has no doc property",
                name
            );
        }
    }

    #[test]
    fn sixteen_threads_draw_on_their_own_docs() {
        let reg = Arc::new(DocRegistry::new(StudioState::new_shared()));
        const THREADS: usize = 16;
        const DRAWS: usize = 200;
        let handles: Vec<_> = (0..THREADS)
            .map(|t| {
                let reg = reg.clone();
                std::thread::spawn(move || {
                    let name = format!("agent-{}", t);
                    let r = call(&reg, "create_canvas", json!({"width": 64, "height": 64, "doc": name}));
                    assert_eq!(r["result"]["isError"], false);
                    let hex = format!("#{:02X}{:02X}00", 10 + t, 200 - t);
                    for i in 0..DRAWS {
                        let x = (i % 64) as i64;
                        let y = (i / 64) as i64 + (t as i64 % 8) * 4;
                        let r = call(&reg, "set_pixels", json!({"doc": name, "pixels": [{"x": x, "y": y, "hex": hex}]}));
                        assert_eq!(r["result"]["isError"], false);
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(reg.len(), THREADS);
        assert_eq!(reg.main().lock().unwrap().revision, 0);
        for t in 0..THREADS {
            let state = reg.get(&format!("agent-{}", t)).unwrap();
            let g = state.lock().unwrap();
            let want = RgbaColor::rgb((10 + t) as u8, (200 - t) as u8, 0);
            let mut expected = std::collections::HashSet::new();
            for i in 0..DRAWS {
                expected.insert(((i % 64) as i32, (i / 64) as i32 + (t as i32 % 8) * 4));
            }
            let mut painted = 0;
            for y in 0..64 {
                for x in 0..64 {
                    let px = g.doc.get_pixel(x, y).unwrap();
                    if expected.contains(&(x, y)) {
                        assert_eq!(px, want, "agent-{} missing pixel at {},{}", t, x, y);
                        painted += 1;
                    } else {
                        assert_eq!(px, RgbaColor::TRANSPARENT, "agent-{} has stray pixel at {},{}", t, x, y);
                    }
                }
            }
            assert_eq!(painted, expected.len());
        }
        let m = reg.main().lock().unwrap();
        for y in 0..m.doc.height as i32 {
            for x in 0..m.doc.width as i32 {
                assert_ne!(m.doc.get_pixel(x, y), Some(RgbaColor::rgb(10, 200, 0)));
            }
        }
    }
}

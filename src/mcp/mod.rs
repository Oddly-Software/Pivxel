mod anim;
mod art;
mod tiles;
mod sprite_ops;
mod select;
mod sheets;
mod render;
mod text;
pub mod bridge;
pub mod handlers;
pub mod protocol;
pub mod registry;
pub mod server;

pub const DEFAULT_MCP_PORT: u16 = 3847;

pub use bridge::{run_bridge_loop, run_mcp_bridge};
pub use handlers::{
    handle_jsonrpc_value, handle_jsonrpc_value_with_outcome, handle_raw_json, tool_definitions,
    McpCallOutcome,
};
pub use protocol::{
    extract_request_id, parse_single_request, JsonRpcError, JsonRpcResponse, ParsedRequest,
    INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND, PARSE_ERROR, SERVER_ERROR,
};
pub use registry::DocRegistry;
pub use server::{run_stdio_loop, run_stdio_server, start_http_server, McpHttpServerHandle};

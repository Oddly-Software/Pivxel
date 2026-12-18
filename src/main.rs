use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser;
use pivxel::app::{PivxelApp, PivxelEvent};
use pivxel::canvas::{RepaintCallback, StudioState};
use pivxel::mcp::{DocRegistry, run_mcp_bridge, run_stdio_server, start_http_server, DEFAULT_MCP_PORT};
use pivxel::prefs::Preferences;
use pivxel::ui::McpStatus;
use winit::event_loop::{EventLoop, EventLoopProxy};

#[derive(Debug, Parser)]
#[command(
    name = "pivxel",
    version,
    about = "Pivxel — open-source pixel-art studio with built-in MCP server"
)]
struct Cli {
    #[arg(
        long,
        conflicts_with = "mcp_bridge",
        help = "Run as a headless stdio MCP server (no GUI window)"
    )]
    mcp_stdio: bool,

    #[arg(
        long,
        conflicts_with = "mcp_stdio",
        help = "Run as a headless stdio-to-HTTP MCP bridge forwarding to a running Pivxel GUI"
    )]
    mcp_bridge: bool,

    #[arg(
        long,
        default_value_t = DEFAULT_MCP_PORT,
        help = "Port for the local MCP HTTP/SSE server or bridge target"
    )]
    mcp_port: u16,

    #[arg(
        long,
        help = "Full target URL override for --mcp-bridge (e.g., http://127.0.0.1:3847/mcp)"
    )]
    mcp_url: Option<String>,

    #[arg(long, help = "Disable the built-in MCP HTTP/SSE server in GUI mode")]
    no_mcp_http: bool,

    /// Sprite to open on launch (.pivxel, .pvx, .aseprite/.ase or .png).
    /// Windows passes this when you double-click an associated file.
    #[arg(value_name = "FILE")]
    file: Option<std::path::PathBuf>,
}

/// An explicit --mcp-port wins; otherwise the port from Preferences.
fn effective_port(cli_port: u16, prefs: &Preferences) -> u16 {
    if cli_port != DEFAULT_MCP_PORT { cli_port } else { prefs.mcp_port }
}

fn build_repaint_callback(proxy: EventLoopProxy<PivxelEvent>) -> RepaintCallback {
    Arc::new(move || {
        let _ = proxy.send_event(PivxelEvent::Repaint);
    })
}

fn run_gui(cli: &Cli) -> Result<(), String> {
    let event_loop = EventLoop::<PivxelEvent>::with_user_event()
        .build()
        .map_err(|e| format!("Failed to create event loop: {}", e))?;
    let proxy = event_loop.create_proxy();

    let state = StudioState::new_shared();
    let registry = DocRegistry::new_shared(state.clone());
    let repaint = build_repaint_callback(proxy);
    let prefs = Preferences::load();

    let (mcp_status, http_handle) = if cli.no_mcp_http || !prefs.mcp_enabled {
        (McpStatus::Off, None)
    } else {
        let addr = SocketAddr::from(([127, 0, 0, 1], effective_port(cli.mcp_port, &prefs)));
        match start_http_server(addr, registry.clone(), repaint) {
            Ok(handle) => {
                eprintln!("Pivxel MCP listening on http://127.0.0.1:{}", handle.port);
                let port = handle.port;
                (McpStatus::Listening(port), Some(handle))
            }
            Err(err) => {
                eprintln!("Pivxel MCP HTTP server unavailable: {}", err);
                (McpStatus::Unavailable(err), None)
            }
        }
    };

    let mut app = PivxelApp::new(state, mcp_status, http_handle);
    app.docs = registry;
    app.start_on_home();
    if let Some(file) = &cli.file {
        app.open_path_unchecked(file);
    }
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("Failed to run Pivxel GUI: {}", e))
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    let result = if cli.mcp_stdio {
        run_stdio_server(StudioState::new_shared())
    } else if cli.mcp_bridge {
        let target_url = cli
            .mcp_url
            .unwrap_or_else(|| format!("http://127.0.0.1:{}/mcp", effective_port(cli.mcp_port, &Preferences::load())));
        run_mcp_bridge(&target_url)
    } else {
        run_gui(&cli)
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Error: {}", err);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_defaults_and_modes() {
        let default_cli = Cli::try_parse_from(["pivxel"]).unwrap();
        assert!(!default_cli.mcp_stdio);
        assert!(!default_cli.mcp_bridge);
        assert_eq!(default_cli.mcp_port, DEFAULT_MCP_PORT);
        assert!(!default_cli.no_mcp_http);
        assert!(default_cli.mcp_url.is_none());

        let stdio_cli = Cli::try_parse_from(["pivxel", "--mcp-stdio"]).unwrap();
        assert!(stdio_cli.mcp_stdio);

        let bridge_cli = Cli::try_parse_from([
            "pivxel",
            "--mcp-bridge",
            "--mcp-port",
            "4100",
            "--mcp-url",
            "http://127.0.0.1:4100/mcp",
        ])
        .unwrap();
        assert!(bridge_cli.mcp_bridge);
        assert_eq!(bridge_cli.mcp_port, 4100);
        assert_eq!(
            bridge_cli.mcp_url.as_deref(),
            Some("http://127.0.0.1:4100/mcp")
        );

        let no_http_cli = Cli::try_parse_from(["pivxel", "--no-mcp-http"]).unwrap();
        assert!(no_http_cli.no_mcp_http);

        assert!(Cli::try_parse_from(["pivxel", "--mcp-stdio", "--mcp-bridge"]).is_err());

        // Double-clicking a sprite in Explorer runs `pivxel.exe "<path>"`.
        let open_cli = Cli::try_parse_from(["pivxel", "C:\\art\\frog.pivxel"]).unwrap();
        assert_eq!(open_cli.file.as_deref(), Some(std::path::Path::new("C:\\art\\frog.pivxel")));
        assert!(default_cli.file.is_none());
    }
}

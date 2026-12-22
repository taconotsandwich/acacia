//! A Model Context Protocol (MCP) server that lets an agent drive a RUNNING
//! Acacia editor or a headless authoring session.
//!
//! It serves MCP through the Rust SDK (`rmcp`) and forwards each tool call to
//! the control socket of the one host it was told to target. So against a live
//! editor, tool calls land on the same `EditorSession` the window renders --
//! edits repaint the window, a rendered frame is the on-screen pixels, and play
//! drives the visible simulation.
//!
//! Two transports serve the same handler. Stdio is the default and is what a
//! locally launched agent gets; [`McpOptions::http`] serves the streamable HTTP
//! transport instead, which is the one an agent on another machine can reach at
//! all.

#![forbid(unsafe_code)]

mod error;
mod http;
mod server;
mod tools;

use std::path::PathBuf;

use acacia_editor_client::{EditorClient, resolve_target};
use rmcp::ServiceExt;

pub use acacia_editor_client::Target;
pub use acacia_editor_protocol::editor_lock::HostMode;
pub use error::McpServerError;
pub use http::{DEFAULT_HTTP_ADDRESS, HttpOptions, HttpTransportError, TlsFiles};

use server::EditorMcpServer;

/// What one server serves, and how it is reached.
pub struct McpOptions {
    /// The socket to use outright; without one the target's project finds it.
    pub socket: Option<PathBuf>,
    /// The host every tool call must reach.
    pub target: Target,
    /// Selects the streamable HTTP transport; `None` keeps stdio.
    pub http: Option<HttpOptions>,
}

/// Serve until the client hangs up (stdio) or the listener fails (HTTP). A
/// current-thread runtime is enough for either: every tool call is asynchronous
/// down to the editor socket, so a call in flight parks its task rather than a
/// thread, and both the SDK's service loop and the HTTP accept loop are tasks
/// on this one thread (see `EditorMcpServer`).
pub fn serve(options: McpOptions) -> Result<(), McpServerError> {
    initialize_editor_registry();
    if let Some(http) = &options.http {
        http.refuse_plain_off_loopback()?;
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(McpServerError::BuildRuntime)?
        .block_on(run(options))
}

async fn run(options: McpOptions) -> Result<(), McpServerError> {
    let started = std::time::Instant::now();
    tracing::info!(target: "acacia::mcp", "mcp startup resolving target");
    let client = resolve_target(options.socket, options.target).map_err(McpServerError::ResolveTarget)?;
    tracing::info!(
        target: "acacia::mcp",
        elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
        "mcp target resolved"
    );
    match options.http {
        Some(http) => Ok(http::serve(http, client).await?),
        None => serve_stdio(client).await,
    }
}

/// Serve one stdio client -- the agent that launched this process -- until it
/// closes the pipe.
async fn serve_stdio(client: EditorClient) -> Result<(), McpServerError> {
    let running = EditorMcpServer::new(client)
        .serve(rmcp::transport::io::stdio())
        .await
        .map_err(|source| McpServerError::Initialize(Box::new(source)))?;
    running.waiting().await.map_err(McpServerError::ServiceTask)?;
    Ok(())
}

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

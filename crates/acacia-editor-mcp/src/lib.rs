//! A Model Context Protocol (MCP) server that lets an agent work on an Acacia
//! project, in a running editor and beside it.
//!
//! It serves MCP through the Rust SDK (`rmcp`) and hands each tool call to the
//! [`ToolHost`] it was given, which knows where the call's route runs. So with a
//! live editor open, edits land on the same `EditorSession` the window renders:
//! they repaint the window, a rendered frame is the on-screen pixels, and play
//! drives the visible simulation.
//!
//! Two transports serve the same handler. [`Transport::Stdio`] is what a locally
//! launched agent gets; [`Transport::Http`] serves the streamable HTTP transport
//! instead, which is the one an agent on another machine can reach at all.

#![forbid(unsafe_code)]

mod error;
mod host;
mod http;
mod server;
mod tools;

use std::fs::File;
use std::sync::Arc;

use rmcp::ServiceExt;

pub use error::McpServerError;
pub use host::{HostError, ToolHost};
pub use http::{DEFAULT_HTTP_ADDRESS, HttpOptions, HttpTransportError, TlsFiles};
pub use tools::ToolCall;

use server::EditorMcpServer;

/// How agents reach a server.
pub enum Transport {
    /// One agent, the one that launched this process, over a pair of pipes. They
    /// carry nothing but the protocol, so whoever starts the server takes them
    /// from the process's standard streams first when a host prints on those.
    Stdio { input: File, output: File },
    /// Every agent that can reach the address, over streamable HTTP.
    Http(HttpOptions),
}

/// Serve the answers of `host` until the client hangs up (stdio) or the listener
/// fails (HTTP). A current-thread runtime is enough for either: every tool call
/// is asynchronous down to its host, so a call in flight parks its task rather
/// than a thread, and both the SDK's service loop and the HTTP accept loop are
/// tasks on this one thread (see `EditorMcpServer`).
pub fn serve(host: Arc<dyn ToolHost>, transport: Transport) -> Result<(), McpServerError> {
    initialize_editor_registry();
    if let Transport::Http(options) = &transport {
        options.refuse_plain_off_loopback()?;
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(McpServerError::BuildRuntime)?
        .block_on(run(host, transport))
}

async fn run(host: Arc<dyn ToolHost>, transport: Transport) -> Result<(), McpServerError> {
    tracing::info!(target: "acacia::mcp", "mcp server starting");
    match transport {
        Transport::Http(options) => Ok(http::serve(options, host).await?),
        Transport::Stdio { input, output } => serve_stdio(host, input, output).await,
    }
}

/// Serve one stdio client until it closes the pipe.
async fn serve_stdio(host: Arc<dyn ToolHost>, input: File, output: File) -> Result<(), McpServerError> {
    let pipes = (tokio::fs::File::from_std(input), tokio::fs::File::from_std(output));
    let running = EditorMcpServer::new(host)
        .serve(pipes)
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

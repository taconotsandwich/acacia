//! `acacia-editor-mcp` -- a Model Context Protocol (MCP) server that lets an agent
//! drive the RUNNING Acacia editor.
//!
//! It serves MCP over stdio through the Rust SDK (`rmcp`) and forwards each tool
//! call to the live editor's control socket (opened by the shell with
//! `ACACIA_EDITOR_SHELL_SERVE=<path>`). So tool calls land on the same
//! `EditorSession` the window renders -- edits repaint the window, `render_frame`
//! returns the on-screen pixels, and `play` drives the visible simulation.
//!
//! Usage: `acacia-editor-mcp --socket <path>` (or `ACACIA_EDITOR_MCP_SOCKET=<path>`).

mod proxy;
mod server;
mod tools;

use std::path::PathBuf;
use std::process::ExitCode;

use rmcp::ServiceExt;

use proxy::ShellProxy;
use server::EditorMcpServer;

const DEFAULT_SOCKET: &str = "/tmp/acacia-editor.sock";

/// Serve until the client hangs up. A current-thread runtime is enough: the
/// SDK's service loop is one task and every tool call is asynchronous down to
/// the editor socket, so nothing here blocks a thread (see [`EditorMcpServer`]).
#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let server = EditorMcpServer::new(ShellProxy::new(resolve_socket_path()));
    let running = match server.serve(rmcp::transport::io::stdio()).await {
        Ok(running) => running,
        Err(err) => {
            eprintln!("acacia-editor-mcp: MCP initialize failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    match running.waiting().await {
        Ok(_) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("acacia-editor-mcp: MCP service task failed: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Resolve the editor control socket from `--socket <path>`, else the
/// `ACACIA_EDITOR_MCP_SOCKET` env var, else a default.
fn resolve_socket_path() -> PathBuf {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => {
                if let Some(path) = args.next() {
                    return PathBuf::from(path);
                }
            }
            other => {
                if let Some(path) = other.strip_prefix("--socket=") {
                    return PathBuf::from(path);
                }
            }
        }
    }
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_MCP_SOCKET") {
        return PathBuf::from(path);
    }
    PathBuf::from(DEFAULT_SOCKET)
}

#[cfg(test)]
#[path = "tests/main/mod.rs"]
mod tests;

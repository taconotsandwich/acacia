//! The streamable HTTP transport: the same [`EditorMcpServer`] mounted on axum
//! at `/mcp`, spoken over TCP instead of a pipe. That is what an agent on
//! another machine can reach, and what stdio over a locally launched child
//! process cannot offer at all.
//!
//! Every HTTP session shares one [`EditorMcpServer`], and so one [`ShellProxy`]
//! and its idle connections: there is one live editor behind this process, and
//! concurrent agents' calls each hold a connection of their own to it while
//! they are in flight.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::net::TcpListener;

use crate::proxy::ShellProxy;
use crate::server::EditorMcpServer;

/// The path the MCP endpoint is mounted at, so a client's URL is
/// `http://<address>/mcp`.
pub const MCP_PATH: &str = "/mcp";

/// Bind `address` and serve MCP there until the listener fails.
pub async fn serve(address: SocketAddr, socket: PathBuf) -> Result<(), String> {
    serve_on(bind(address).await?, socket).await
}

/// The binding half of [`serve`], split off so a caller that asked for port 0 --
/// the tests -- can learn which port it actually got before serving on it.
pub async fn bind(address: SocketAddr) -> Result<TcpListener, String> {
    TcpListener::bind(address)
        .await
        .map_err(|err| format!("cannot bind the HTTP transport to {address}: {err}"))
}

/// Serve MCP on an already bound listener.
pub async fn serve_on(listener: TcpListener, socket: PathBuf) -> Result<(), String> {
    let address = listener
        .local_addr()
        .map_err(|err| format!("the HTTP transport listener has no address: {err}"))?;
    eprintln!("acacia-editor-mcp: serving MCP on http://{address}{MCP_PATH}");
    axum::serve(listener, router(socket, address))
        .await
        .map_err(|err| format!("the HTTP transport stopped: {err}"))
}

fn router(socket: PathBuf, address: SocketAddr) -> Router {
    let server = EditorMcpServer::new(ShellProxy::new(socket));
    let service: StreamableHttpService<EditorMcpServer, LocalSessionManager> =
        StreamableHttpService::new(
            move || Ok(server.clone()),
            Arc::new(LocalSessionManager::default()),
            config(address),
        );
    Router::new().nest_service(MCP_PATH, service)
}

/// Trust loopback hosts and the selected bind address. A wildcard bind accepts
/// native clients under any hostname, but still restricts browser origins to
/// known hosts at this listener's port. Native clients need no Origin header.
fn config(address: SocketAddr) -> StreamableHttpServerConfig {
    let mut config = StreamableHttpServerConfig::default();
    let ip = address.ip().to_string();
    if !address.ip().is_unspecified() && !config.allowed_hosts.contains(&ip) {
        config.allowed_hosts.push(ip);
    }
    config.allowed_origins = config
        .allowed_hosts
        .iter()
        .map(|host| {
            let host = if host.contains(':') {
                format!("[{host}]")
            } else {
                host.clone()
            };
            format!("http://{host}:{}", address.port())
        })
        .collect();
    if address.ip().is_unspecified() {
        config = config.disable_allowed_hosts();
    }
    config
}

#[cfg(test)]
#[path = "tests/http.rs"]
mod tests;

//! The streamable HTTP transport: the same [`EditorMcpServer`] mounted on axum
//! at `/mcp`, spoken over TCP instead of a pipe. That is what an agent on
//! another machine can reach, and what stdio over a locally launched child
//! process cannot offer at all.
//!
//! Every HTTP session shares one [`EditorMcpServer`], and so one [`ShellProxy`]:
//! there is one live editor behind this process, and concurrent agents queue on
//! its mutex instead of each opening a control connection of its own.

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

/// The SDK validates the inbound `Host` against a loopback-only list, which is
/// the DNS-rebinding defence a locally bound server wants and the default here.
/// A bind the operator asked for elsewhere has to be reachable under that
/// address to be of any use, and a wildcard bind can be reached under every
/// address the machine answers to, so the list follows what was asked for.
fn config(address: SocketAddr) -> StreamableHttpServerConfig {
    let config = StreamableHttpServerConfig::default();
    let address = address.ip();
    if address.is_loopback() {
        return config;
    }
    if address.is_unspecified() {
        return config.disable_allowed_hosts();
    }
    let mut hosts = config.allowed_hosts.clone();
    hosts.push(address.to_string());
    config.with_allowed_hosts(hosts)
}

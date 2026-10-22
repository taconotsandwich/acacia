//! The streamable HTTP transport: the same [`EditorMcpServer`] mounted on axum
//! at `/mcp`, spoken over TCP instead of a pipe. That is what an agent on
//! another machine can reach, and what stdio over a locally launched child
//! process cannot offer at all.
//!
//! Every HTTP session shares one [`EditorMcpServer`], and so one [`ShellProxy`]
//! and its idle connections: there is one live editor behind this process, and
//! concurrent agents' calls each hold a connection of their own to it while
//! they are in flight.
//!
//! Whoever reaches this endpoint controls the editor, so a listener bound
//! anywhere but loopback requires `Authorization: Bearer <token>` on every
//! request: the token supplied in `ACACIA_EDITOR_MCP_HTTP_TOKEN`, or a fresh one
//! written to a file only this user can read. A loopback listener requires a
//! token only when one was supplied.

use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::net::TcpListener;

use crate::proxy::{EditorTarget, ShellProxy};
use crate::server::EditorMcpServer;

/// The path the MCP endpoint is mounted at, so a client's URL is
/// `http://<address>/mcp`.
pub const MCP_PATH: &str = "/mcp";

/// The bearer token every request to a listener must carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpToken(Arc<str>);

impl HttpToken {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The token a listener at `address` requires: `supplied` when there is one,
/// otherwise, off loopback, a fresh random token written to
/// `mcp-http-<port>.token` in `dir`, readable by this user alone. A loopback
/// listener with nothing supplied requires none.
pub fn token_for(
    address: SocketAddr,
    supplied: Option<String>,
    dir: &Path,
) -> Result<Option<HttpToken>, String> {
    if let Some(token) = supplied {
        return Ok(Some(HttpToken(token.into())));
    }
    if address.ip().is_loopback() {
        return Ok(None);
    }
    let token = random_token()?;
    let path = dir.join(format!("mcp-http-{}.token", address.port()));
    write_private(&path, token.as_bytes())
        .map_err(|err| format!("cannot write the HTTP token to {}: {err}", path.display()))?;
    eprintln!(
        "acacia-editor-mcp: every request needs 'Authorization: Bearer <token>'; the token is in {}",
        path.display()
    );
    Ok(Some(HttpToken(token.into())))
}

/// 32 random bytes as hex.
fn random_token() -> Result<String, String> {
    let mut bytes = [0_u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .map_err(|err| format!("cannot read random bytes for the HTTP token: {err}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Replace `path` with `contents`, readable and writable by this user alone.
fn write_private(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;

    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(contents)
}

/// Bind the listener [`serve_on`] serves, so a caller that asked for port 0
/// learns which port it actually got before serving on it.
pub async fn bind(address: SocketAddr) -> Result<TcpListener, String> {
    TcpListener::bind(address)
        .await
        .map_err(|err| format!("cannot bind the HTTP transport to {address}: {err}"))
}

/// Serve MCP on an already bound listener, for the editor `editor` names.
pub async fn serve_on(
    listener: TcpListener,
    editor: impl Into<EditorTarget>,
    token: Option<HttpToken>,
) -> Result<(), String> {
    let address = listener
        .local_addr()
        .map_err(|err| format!("the HTTP transport listener has no address: {err}"))?;
    eprintln!("acacia-editor-mcp: serving MCP on http://{address}{MCP_PATH}");
    axum::serve(listener, router(editor.into(), address, token))
        .await
        .map_err(|err| format!("the HTTP transport stopped: {err}"))
}

fn router(editor: EditorTarget, address: SocketAddr, token: Option<HttpToken>) -> Router {
    let server = EditorMcpServer::new(ShellProxy::new(editor));
    let service: StreamableHttpService<EditorMcpServer, LocalSessionManager> =
        StreamableHttpService::new(
            move || Ok(server.clone()),
            Arc::new(LocalSessionManager::default()),
            config(address),
        );
    let router = Router::new().nest_service(MCP_PATH, service);
    match token {
        Some(token) => router.layer(middleware::from_fn_with_state(token, require_token)),
        None => router,
    }
}

/// Pass a request on only when it carries the listener's bearer token.
async fn require_token(State(token): State<HttpToken>, request: Request, next: Next) -> Response {
    let presented = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    if presented.is_some_and(|presented| same_secret(presented, token.as_str())) {
        return next.run(request).await;
    }
    (
        StatusCode::UNAUTHORIZED,
        [(WWW_AUTHENTICATE, "Bearer")],
        "this MCP endpoint needs 'Authorization: Bearer <token>'",
    )
        .into_response()
}

/// Compare two secrets in time that depends on their length only.
fn same_secret(presented: &str, expected: &str) -> bool {
    presented.len() == expected.len()
        && presented
            .bytes()
            .zip(expected.bytes())
            .fold(0_u8, |difference, (left, right)| {
                difference | (left ^ right)
            })
            == 0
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

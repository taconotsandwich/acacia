//! The streamable HTTP transport: the same [`EditorMcpServer`] mounted on axum
//! at `/mcp`, spoken over TCP instead of a pipe. That is what an agent on
//! another machine can reach, and what stdio over a locally launched child
//! process cannot offer at all.
//!
//! Every HTTP session shares one [`EditorMcpServer`]: there is one host behind
//! this process, and concurrent agents' calls each hold a connection of their
//! own to it while they are in flight.
//!
//! Whoever reaches this endpoint controls the editor, so a listener bound
//! anywhere but loopback requires `Authorization: Bearer <token>` on every
//! request: the token supplied in `ACACIA_EDITOR_MCP_HTTP_TOKEN`, or a fresh one
//! written to a file only this user can read. A loopback listener requires a
//! token only when one was supplied.
//!
//! `ACACIA_EDITOR_MCP_HTTP_READ_TOKEN` supplies a second token, whose holder can
//! list, observe and run queries and nothing else. Its requests reach a server of
//! their own, so no session opened with one can be carried on with the other.
//!
//! A certificate and key put the listener behind TLS. Tokens cross plain HTTP in
//! the clear, so `main` refuses that off loopback unless told otherwise.

use std::fmt;
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::http::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tower::ServiceExt;

use crate::server::EditorMcpServer;
use acacia_editor_client::EditorClient;

/// The path the MCP endpoint is mounted at, so a client's URL is
/// `http://<address>/mcp`.
pub const MCP_PATH: &str = "/mcp";

/// How long a client gets to finish its TLS handshake.
const TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long to wait after a failed accept, which usually means this process is
/// out of descriptors and would fail again at once.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

/// The PEM files of a listener's certificate chain and private key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsFiles {
    pub cert: PathBuf,
    pub key: PathBuf,
}

/// The bearer token every request to a listener must carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpToken(Arc<str>);

impl HttpToken {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Who a listener lets in.
#[derive(Clone, Debug, Default)]
pub struct Access {
    /// Grants full control. With none, nothing is asked of anyone.
    pub full: Option<HttpToken>,
    /// Grants reading only. Never set without `full`, which would leave a caller
    /// with no token more than a caller with this one.
    pub read_only: Option<HttpToken>,
}

/// Failure configuring, binding, or serving the MCP streamable HTTP transport.
#[derive(Debug)]
pub enum HttpTransportError {
    IdenticalTokens,
    RandomToken(std::io::Error),
    WriteTokenFile {
        path: PathBuf,
        source: std::io::Error,
    },
    Bind {
        address: SocketAddr,
        source: std::io::Error,
    },
    LocalAddr(std::io::Error),
    ReadTlsCert {
        path: PathBuf,
        source: rustls::pki_types::pem::Error,
    },
    ReadTlsKey {
        path: PathBuf,
        source: rustls::pki_types::pem::Error,
    },
    ConfigureTls(rustls::Error),
    InvalidTlsCredentials(rustls::Error),
    Serve(std::io::Error),
}

impl fmt::Display for HttpTransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IdenticalTokens => write!(f, "the full and read-only HTTP tokens must differ"),
            Self::RandomToken(source) => write!(f, "cannot read random bytes for the HTTP token: {source}"),
            Self::WriteTokenFile { path, source } => {
                write!(f, "cannot write the HTTP token to {}: {source}", path.display())
            }
            Self::Bind { address, source } => {
                write!(f, "cannot bind the HTTP transport to {address}: {source}")
            }
            Self::LocalAddr(source) => write!(f, "the HTTP transport listener has no address: {source}"),
            Self::ReadTlsCert { path, source } => {
                write!(f, "cannot read the TLS certificate {}: {source}", path.display())
            }
            Self::ReadTlsKey { path, source } => {
                write!(f, "cannot read the TLS key {}: {source}", path.display())
            }
            Self::ConfigureTls(source) => write!(f, "cannot configure TLS: {source}"),
            Self::InvalidTlsCredentials(source) => {
                write!(f, "the TLS certificate and key cannot be used: {source}")
            }
            Self::Serve(source) => write!(f, "the HTTP transport stopped: {source}"),
        }
    }
}

impl std::error::Error for HttpTransportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::IdenticalTokens => None,
            Self::RandomToken(source)
            | Self::WriteTokenFile { source, .. }
            | Self::Bind { source, .. }
            | Self::LocalAddr(source)
            | Self::Serve(source) => Some(source),
            Self::ReadTlsCert { source, .. } | Self::ReadTlsKey { source, .. } => Some(source),
            Self::ConfigureTls(source) | Self::InvalidTlsCredentials(source) => Some(source),
        }
    }
}

/// The tokens a listener at `address` requires.
pub fn access_for(
    address: SocketAddr,
    supplied: Option<String>,
    read_only: Option<String>,
    dir: &Path,
) -> Result<Access, HttpTransportError> {
    let read_only = read_only.map(|token| HttpToken(token.into()));
    let full = token_for(address, supplied, read_only.is_some(), dir)?;
    if read_only.is_some() && full == read_only {
        return Err(HttpTransportError::IdenticalTokens);
    }
    Ok(Access { full, read_only })
}

/// The token a listener at `address` requires: `supplied` when there is one,
/// otherwise, off loopback or when `required`, a fresh random token written to
/// `mcp-http-<port>.token` in `dir`, readable by this user alone. A loopback
/// listener with nothing supplied requires none.
pub fn token_for(
    address: SocketAddr,
    supplied: Option<String>,
    required: bool,
    dir: &Path,
) -> Result<Option<HttpToken>, HttpTransportError> {
    if let Some(token) = supplied {
        return Ok(Some(HttpToken(token.into())));
    }
    if address.ip().is_loopback() && !required {
        return Ok(None);
    }
    let token = random_token()?;
    let path = dir.join(format!("mcp-http-{}.token", address.port()));
    write_private(&path, token.as_bytes()).map_err(|source| HttpTransportError::WriteTokenFile {
        path: path.clone(),
        source,
    })?;
    eprintln!(
        "acacia-editor-mcp: every request needs 'Authorization: Bearer <token>'; the token is in {}",
        path.display()
    );
    Ok(Some(HttpToken(token.into())))
}

/// 32 random bytes as hex.
fn random_token() -> Result<String, HttpTransportError> {
    let mut bytes = [0_u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .map_err(HttpTransportError::RandomToken)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Replace `path` with `contents`, readable and writable by this user alone.
fn write_private(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    acacia_paths::create_private_file(path)?.write_all(contents)
}

/// Bind the listener [`serve_on`] serves, so a caller that asked for port 0
/// learns which port it actually got before serving on it.
pub async fn bind(address: SocketAddr) -> Result<TcpListener, HttpTransportError> {
    TcpListener::bind(address)
        .await
        .map_err(|source| HttpTransportError::Bind { address, source })
}

/// Serve MCP on an already bound listener, for the host `client` targets.
pub async fn serve_on(
    listener: TcpListener,
    client: EditorClient,
    access: Access,
    tls: Option<TlsFiles>,
) -> Result<(), HttpTransportError> {
    let address = listener.local_addr().map_err(HttpTransportError::LocalAddr)?;
    // Before announcing anything, so a bad certificate never looks like a server.
    let acceptor = tls.as_ref().map(tls_acceptor).transpose()?;
    let scheme = if acceptor.is_some() { "https" } else { "http" };
    eprintln!("acacia-editor-mcp: serving MCP on {scheme}://{address}{MCP_PATH}");
    let router = router(client, address, scheme, access);
    match acceptor {
        Some(acceptor) => serve_tls(listener, acceptor, router).await,
        None => axum::serve(listener, router).await.map_err(HttpTransportError::Serve),
    }
}

fn tls_acceptor(files: &TlsFiles) -> Result<TlsAcceptor, HttpTransportError> {
    let certificates = CertificateDer::pem_file_iter(&files.cert)
        .and_then(|certificates| certificates.collect::<Result<Vec<_>, _>>())
        .map_err(|source| HttpTransportError::ReadTlsCert {
            path: files.cert.clone(),
            source,
        })?;
    let key = PrivateKeyDer::from_pem_file(&files.key).map_err(|source| HttpTransportError::ReadTlsKey {
        path: files.key.clone(),
        source,
    })?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(HttpTransportError::ConfigureTls)?
        .with_no_client_auth()
        .with_single_cert(certificates, key)
        .map_err(HttpTransportError::InvalidTlsCredentials)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(config)))
}

/// Accept TLS connections for `router`, which `axum::serve` cannot do. A client's
/// failed handshake or dropped connection is its own and never the listener's.
async fn serve_tls(listener: TcpListener, acceptor: TlsAcceptor, router: Router) -> Result<(), HttpTransportError> {
    loop {
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(err) => {
                eprintln!("acacia-editor-mcp: cannot accept a connection: {err}");
                tokio::time::sleep(ACCEPT_RETRY_DELAY).await;
                continue;
            }
        };
        let acceptor = acceptor.clone();
        let service = TowerToHyperService::new(router.clone());
        tokio::spawn(async move {
            let handshake = tokio::time::timeout(TLS_HANDSHAKE_TIMEOUT, acceptor.accept(stream));
            let Ok(Ok(stream)) = handshake.await else {
                return;
            };
            let _ = hyper::server::conn::http1::Builder::new()
                .timer(TokioTimer::new())
                .serve_connection(TokioIo::new(stream), service)
                .await;
        });
    }
}

fn router(client: EditorClient, address: SocketAddr, scheme: &str, access: Access) -> Router {
    let mount = |server: EditorMcpServer| {
        let service: StreamableHttpService<EditorMcpServer, LocalSessionManager> = StreamableHttpService::new(
            move || Ok(server.clone()),
            Arc::new(LocalSessionManager::default()),
            config(address, scheme),
        );
        Router::new().nest_service(MCP_PATH, service)
    };
    let read_only = access
        .read_only
        .map(|token| (token, mount(EditorMcpServer::read_only(client.fork()))));
    let router = mount(EditorMcpServer::new(client));
    match access.full {
        Some(full) => router.layer(middleware::from_fn_with_state(Gate { full, read_only }, require_token)),
        None => router,
    }
}

/// What a request's token can open: the full server behind this layer, or the
/// read-only one beside it.
#[derive(Clone)]
struct Gate {
    full: HttpToken,
    read_only: Option<(HttpToken, Router)>,
}

/// Pass a request on only when it carries one of the listener's bearer tokens,
/// to the server that token opens.
async fn require_token(State(gate): State<Gate>, request: Request, next: Next) -> Response {
    let presented = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let opens = |token: &HttpToken| presented.is_some_and(|text| same_secret(text, token.as_str()));
    if opens(&gate.full) {
        return next.run(request).await;
    }
    if let Some((_, server)) = gate.read_only.iter().find(|(token, _)| opens(token)) {
        let answer = server.clone().oneshot(request).await;
        return answer.unwrap_or_else(|never| match never {});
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
            .fold(0_u8, |difference, (left, right)| difference | (left ^ right))
            == 0
}

/// Trust loopback hosts and the selected bind address. A wildcard bind accepts
/// native clients under any hostname, but still restricts browser origins to
/// known hosts at this listener's port. Native clients need no Origin header.
fn config(address: SocketAddr, scheme: &str) -> StreamableHttpServerConfig {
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
            format!("{scheme}://{host}:{}", address.port())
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

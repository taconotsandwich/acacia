//! `acacia-editor-mcp` -- a Model Context Protocol (MCP) server that lets an agent
//! drive the RUNNING Acacia editor.
//!
//! It serves MCP through the Rust SDK (`rmcp`) and forwards each tool call to
//! the live editor's control socket (opened by an editor started with
//! `--serve`, or `--serve=<path>`). So tool calls land on the same
//! `EditorSession` the window renders -- edits repaint the window, `render_frame`
//! returns the on-screen pixels, and `play` drives the visible simulation.
//!
//! Two transports serve the same handler. Stdio is the default and is what a
//! locally launched agent gets; `--http` serves the streamable HTTP transport of
//! [`http`] instead, which is the one an agent on another machine can reach at
//! all.
//!
//! Usage: `acacia-editor-mcp [--socket <path>] [--http[=<addr>]]`, or the
//! environment equivalents `ACACIA_EDITOR_MCP_SOCKET=<path>` and
//! `ACACIA_EDITOR_MCP_HTTP=<addr>`. Without either, the socket is the one a
//! bare `--serve` opens in the user's private runtime directory.
//! `ACACIA_EDITOR_MCP_HTTP_TOKEN=<token>` sets the bearer token HTTP requests
//! must carry; it is taken from the environment only, so it never shows in a
//! process listing.

mod http;
mod proxy;
mod server;
mod tools;

use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;

use rmcp::ServiceExt;

use proxy::ShellProxy;
use server::EditorMcpServer;

const SOCKET_ENV: &str = "ACACIA_EDITOR_MCP_SOCKET";
const HTTP_ENV: &str = "ACACIA_EDITOR_MCP_HTTP";
const TOKEN_ENV: &str = "ACACIA_EDITOR_MCP_HTTP_TOKEN";

/// Where a bare `--http` binds: loopback, port 8422. This transport hands
/// whoever reaches it full control of a live editor, so it stays on the
/// loopback interface until an address is asked for explicitly.
const DEFAULT_HTTP_ADDR: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8422);

/// Serve until the client hangs up (stdio) or the listener fails (HTTP). A
/// current-thread runtime is enough for either: every tool call is asynchronous
/// down to the editor socket, so a call in flight parks its task rather than a
/// thread, and both the SDK's service loop and the HTTP accept loop are tasks
/// on this one thread (see [`EditorMcpServer`]).
#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let options = match parse_options(
        std::env::args().skip(1),
        std::env::var_os(SOCKET_ENV),
        std::env::var(HTTP_ENV).ok(),
    ) {
        Ok(options) => options,
        Err(err) => {
            eprintln!("acacia-editor-mcp: {err}");
            return ExitCode::FAILURE;
        }
    };
    let served = match options.http {
        Some(address) => serve_http(address, options.socket).await,
        None => serve_stdio(options.socket).await,
    };
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("acacia-editor-mcp: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Serve one stdio client -- the agent that launched this process -- until it
/// closes the pipe.
async fn serve_stdio(socket: PathBuf) -> Result<(), String> {
    let server = EditorMcpServer::new(ShellProxy::new(socket));
    let running = server
        .serve(rmcp::transport::io::stdio())
        .await
        .map_err(|err| format!("MCP initialize failed: {err}"))?;
    running
        .waiting()
        .await
        .map(|_| ())
        .map_err(|err| format!("MCP service task failed: {err}"))
}

/// Bind the HTTP transport, settle the bearer token its bound address needs,
/// and serve until the listener fails. Binding first means a port of 0 names
/// the token file after the port it actually got.
async fn serve_http(address: SocketAddr, socket: PathBuf) -> Result<(), String> {
    let listener = http::bind(address).await?;
    let bound = listener
        .local_addr()
        .map_err(|err| format!("the HTTP transport listener has no address: {err}"))?;
    let supplied = std::env::var(TOKEN_ENV)
        .ok()
        .filter(|token| !token.is_empty());
    let dir = acacia_paths::runtime::ensure_runtime_dir()
        .map_err(|err| format!("cannot prepare the runtime directory: {err}"))?;
    let token = http::token_for(bound, supplied, &dir)?;
    http::serve_on(listener, socket, token).await
}

/// What the command line and the environment asked this process to serve.
struct Options {
    /// The editor control socket every tool call is forwarded to.
    socket: PathBuf,
    /// `Some(address)` selects the streamable HTTP transport bound there;
    /// `None` keeps stdio.
    http: Option<SocketAddr>,
}

/// Parse `--socket <path>` / `--socket=<path>` and `--http` / `--http=<addr>`,
/// each falling back to its environment variable (an empty `ACACIA_EDITOR_MCP_HTTP`
/// means the default address, so the transport can be selected without naming a
/// port). The environment is passed in rather than read here, which keeps this a
/// function of its inputs.
fn parse_options(
    arguments: impl IntoIterator<Item = String>,
    socket_env: Option<OsString>,
    http_env: Option<String>,
) -> Result<Options, String> {
    let mut socket = None;
    let mut http = None;
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--socket" => {
                let path = arguments
                    .next()
                    .ok_or_else(|| "--socket needs a path".to_string())?;
                socket = Some(PathBuf::from(path));
            }
            "--http" => http = Some(DEFAULT_HTTP_ADDR),
            _ => {
                if let Some(path) = argument.strip_prefix("--socket=") {
                    socket = Some(PathBuf::from(path));
                } else if let Some(address) = argument.strip_prefix("--http=") {
                    http = Some(parse_http_address(address)?);
                } else {
                    return Err(format!("unknown argument '{argument}'"));
                }
            }
        }
    }
    if http.is_none() {
        http = match http_env.as_deref().map(str::trim) {
            Some("") => Some(DEFAULT_HTTP_ADDR),
            Some(address) => Some(parse_http_address(address)?),
            None => None,
        };
    }
    Ok(Options {
        socket: socket
            .or_else(|| socket_env.map(PathBuf::from))
            .unwrap_or_else(acacia_paths::runtime::editor_control_socket),
        http,
    })
}

/// An explicit address is honored as given, non-loopback ones included: reaching
/// the editor from another machine is the whole point of the HTTP transport, and
/// a bad address must fail loudly rather than fall back to a different one.
fn parse_http_address(address: &str) -> Result<SocketAddr, String> {
    address.parse().map_err(|err| {
        format!("'{address}' is not an <address>:<port> for the HTTP transport: {err}")
    })
}

#[cfg(test)]
#[path = "tests/main/mod.rs"]
mod tests;

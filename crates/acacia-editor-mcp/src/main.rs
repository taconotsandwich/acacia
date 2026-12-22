//! `acacia-editor-mcp` -- a Model Context Protocol (MCP) server that lets an agent
//! drive a RUNNING Acacia editor or a headless authoring session.
//!
//! It serves MCP through the Rust SDK (`rmcp`) and forwards each tool call to
//! the control socket of the one host it was told to target. So against a live
//! editor, tool calls land on the same `EditorSession` the window renders --
//! edits repaint the window, a rendered frame is the on-screen pixels, and play
//! drives the visible simulation.
//!
//! Two transports serve the same handler. Stdio is the default and is what a
//! locally launched agent gets; `--http` serves the streamable HTTP transport of
//! [`http`] instead, which is the one an agent on another machine can reach at
//! all.
//!
//! Usage: `acacia-editor-mcp --host <live|headless>
//! (--project <path> | --socket <path>) [--session <id>] [--http[=<addr>]]
//! [--tls-cert <path> --tls-key <path>] [--allow-plain-http]`, or the environment
//! equivalents `ACACIA_EDITOR_MCP_PROJECT=<path>`,
//! `ACACIA_EDITOR_MCP_SOCKET=<path>` and `ACACIA_EDITOR_MCP_HTTP=<addr>`.
//! `--project` finds the editor that has that project open; `--socket` names a
//! socket outright, and with `--project` also checks which project it has open.
//! A missing target is an error rather than a guess.
//! `ACACIA_EDITOR_MCP_HTTP_TOKEN=<token>` sets the bearer token HTTP requests
//! must carry, and `ACACIA_EDITOR_MCP_HTTP_READ_TOKEN=<token>` one that can only
//! read; they are taken from the environment only, so they never show in a
//! process listing.

#![forbid(unsafe_code)]

mod http;
mod server;
mod tools;

use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;

use acacia_editor_client::{EditorClient, Target, resolve_target};
use acacia_editor_protocol::editor_lock::HostMode;
use rmcp::ServiceExt;

use server::EditorMcpServer;

const PROJECT_ENV: &str = "ACACIA_EDITOR_MCP_PROJECT";
const SOCKET_ENV: &str = "ACACIA_EDITOR_MCP_SOCKET";
const HTTP_ENV: &str = "ACACIA_EDITOR_MCP_HTTP";
const TOKEN_ENV: &str = "ACACIA_EDITOR_MCP_HTTP_TOKEN";
const READ_TOKEN_ENV: &str = "ACACIA_EDITOR_MCP_HTTP_READ_TOKEN";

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
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("acacia-editor-mcp: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    initialize_editor_registry();
    let options = parse_options(
        std::env::args().skip(1),
        std::env::var_os(PROJECT_ENV),
        std::env::var_os(SOCKET_ENV),
        std::env::var(HTTP_ENV).ok(),
    )?;
    let _trace_guard = acacia_process_supervisor::init_process_logging(
        acacia_process_supervisor::TraceConfig::new(options.trace_out.clone()),
        "warn",
        None,
    )
    .map_err(|err| format!("failed to initialize tracing: {err}"))?;
    let started = std::time::Instant::now();
    tracing::info!(target: "acacia::mcp", "mcp startup resolving target");
    let client = resolve_target(options.socket, options.target).map_err(|error| error.to_string())?;
    tracing::info!(
        target: "acacia::mcp",
        elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
        "mcp target resolved"
    );
    match options.http {
        Some(address) => serve_http(address, options.tls, client).await,
        None => serve_stdio(client).await,
    }
}

/// Serve one stdio client -- the agent that launched this process -- until it
/// closes the pipe.
async fn serve_stdio(client: EditorClient) -> Result<(), String> {
    let running = EditorMcpServer::new(client)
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
async fn serve_http(address: SocketAddr, tls: Option<http::TlsFiles>, client: EditorClient) -> Result<(), String> {
    let listener = http::bind(address).await.map_err(|error| error.to_string())?;
    let bound = listener
        .local_addr()
        .map_err(|err| format!("the HTTP transport listener has no address: {err}"))?;
    let token_from = |name| std::env::var(name).ok().filter(|token| !token.is_empty());
    let dir = acacia_paths::runtime::ensure_runtime_dir()
        .map_err(|err| format!("cannot prepare the runtime directory: {err}"))?;
    let access = http::access_for(bound, token_from(TOKEN_ENV), token_from(READ_TOKEN_ENV), &dir)
        .map_err(|error| error.to_string())?;
    http::serve_on(listener, client, access, tls)
        .await
        .map_err(|error| error.to_string())
}

/// What the command line and the environment asked this process to serve.
struct Options {
    /// The socket to use outright; without one the target's project finds it.
    socket: Option<PathBuf>,
    /// The host every tool call must reach.
    target: Target,
    /// `Some(address)` selects the streamable HTTP transport bound there;
    /// `None` keeps stdio.
    http: Option<SocketAddr>,
    /// The certificate and key that put the HTTP transport behind TLS.
    tls: Option<http::TlsFiles>,
    /// Optional Chrome/Perfetto trace output path.
    trace_out: Option<PathBuf>,
}

/// Parse `--host <live|headless>`, `--project <path>`, `--socket <path>`,
/// `--session <id>`, `--tls-cert <path>`, `--tls-key <path>`, `--allow-plain-http`,
/// `--trace-out <path>`,
/// and `--http` / `--http=<addr>`, with `=` forms of all but the bare flags. The
/// project and socket fall back to their environment variables
/// (an empty `ACACIA_EDITOR_MCP_HTTP` means the default address, so the transport
/// can be selected without naming a port). The environment is passed in rather
/// than read here, which keeps this a function of its inputs.
///
/// The command line names the host before the environment does: when it gives a
/// project or a socket, the environment's are ignored.
fn parse_options(
    arguments: impl IntoIterator<Item = String>,
    project_env: Option<OsString>,
    socket_env: Option<OsString>,
    http_env: Option<String>,
) -> Result<Options, String> {
    let mut mode = None;
    let mut project = None;
    let mut socket = None;
    let mut session = None;
    let mut http = None;
    let mut tls_cert = None;
    let mut tls_key = None;
    let mut trace_out = None;
    let mut allow_plain_http = false;
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if argument == "--http" {
            http = Some(DEFAULT_HTTP_ADDR);
            continue;
        }
        if argument == "--allow-plain-http" {
            allow_plain_http = true;
            continue;
        }
        if let Some(address) = argument.strip_prefix("--http=") {
            http = Some(parse_http_address(address)?);
            continue;
        }
        let (name, joined) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (argument.as_str(), None),
        };
        if !matches!(
            name,
            "--host" | "--project" | "--socket" | "--session" | "--tls-cert" | "--tls-key" | "--trace-out"
        ) {
            return Err(format!("unknown argument '{argument}'"));
        }
        let value = match joined {
            Some(value) => value,
            None => arguments.next().ok_or_else(|| format!("{name} needs a value"))?,
        };
        match name {
            "--host" => mode = Some(parse_host_mode(&value)?),
            "--project" => project = Some(PathBuf::from(value)),
            "--socket" => socket = Some(PathBuf::from(value)),
            "--tls-cert" => tls_cert = Some(PathBuf::from(value)),
            "--tls-key" => tls_key = Some(PathBuf::from(value)),
            "--trace-out" => trace_out = Some(PathBuf::from(value)),
            _ => session = Some(value),
        }
    }
    if http.is_none() {
        http = match http_env.as_deref().map(str::trim) {
            Some("") => Some(DEFAULT_HTTP_ADDR),
            Some(address) => Some(parse_http_address(address)?),
            None => None,
        };
    }
    if project.is_none() && socket.is_none() {
        project = project_env.map(PathBuf::from);
        socket = socket_env.map(PathBuf::from);
    }
    let mode = mode.ok_or("Configure --host live or --host headless explicitly")?;
    if socket.is_none() && project.is_none() {
        return Err("Select a host with --socket or --project, optionally --session".into());
    }
    let tls = match (tls_cert, tls_key) {
        (Some(cert), Some(key)) => Some(http::TlsFiles { cert, key }),
        (None, None) => None,
        _ => return Err("--tls-cert and --tls-key go together".into()),
    };
    match http {
        None if tls.is_some() => return Err("--tls-cert and --tls-key need --http".into()),
        Some(address) if !address.ip().is_loopback() && tls.is_none() && !allow_plain_http => {
            return Err(format!(
                "serving {address} without TLS sends its bearer token in the clear; \
                 pass --tls-cert and --tls-key, or --allow-plain-http"
            ));
        }
        _ => {}
    }
    Ok(Options {
        socket,
        target: Target { mode, project, session },
        http,
        tls,
        trace_out,
    })
}

fn parse_host_mode(value: &str) -> Result<HostMode, String> {
    match value {
        "live" => Ok(HostMode::Live),
        "headless" => Ok(HostMode::Headless),
        _ => Err("--host must be live or headless".into()),
    }
}

/// An explicit address is honored as given, non-loopback ones included: reaching
/// the editor from another machine is the whole point of the HTTP transport, and
/// a bad address must fail loudly rather than fall back to a different one.
fn parse_http_address(address: &str) -> Result<SocketAddr, String> {
    address
        .parse()
        .map_err(|err| format!("'{address}' is not an <address>:<port> for the HTTP transport: {err}"))
}

#[cfg(test)]
#[path = "tests/main/mod.rs"]
mod tests;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}

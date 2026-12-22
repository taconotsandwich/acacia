//! The command line and the environment of the MCP server in [`acacia_editor_mcp`].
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

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use acacia_editor_client::Target;
use acacia_editor_mcp::{DEFAULT_HTTP_ADDRESS, HttpOptions, McpOptions, TlsFiles};
use acacia_editor_protocol::editor_lock::HostMode;

const PROJECT_ENV: &str = "ACACIA_EDITOR_MCP_PROJECT";
const SOCKET_ENV: &str = "ACACIA_EDITOR_MCP_SOCKET";
const HTTP_ENV: &str = "ACACIA_EDITOR_MCP_HTTP";
const TOKEN_ENV: &str = "ACACIA_EDITOR_MCP_HTTP_TOKEN";
const READ_TOKEN_ENV: &str = "ACACIA_EDITOR_MCP_HTTP_READ_TOKEN";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("acacia-editor-mcp: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let Options { mut server, trace_out } = parse_options(
        std::env::args().skip(1),
        std::env::var_os(PROJECT_ENV),
        std::env::var_os(SOCKET_ENV),
        std::env::var(HTTP_ENV).ok(),
    )?;
    if let Some(http) = &mut server.http {
        http.token = std::env::var(TOKEN_ENV).ok();
        http.read_only_token = std::env::var(READ_TOKEN_ENV).ok();
    }
    let _trace_guard = acacia_process_supervisor::init_process_logging(
        acacia_process_supervisor::TraceConfig::new(trace_out),
        "warn",
        None,
    )
    .map_err(|err| format!("failed to initialize tracing: {err}"))?;
    acacia_editor_mcp::serve(server).map_err(|err| err.to_string())
}

/// What the command line and the environment asked this process to serve.
struct Options {
    server: McpOptions,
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
            http = Some(DEFAULT_HTTP_ADDRESS);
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
            Some("") => Some(DEFAULT_HTTP_ADDRESS),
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
        (Some(cert), Some(key)) => Some(TlsFiles { cert, key }),
        (None, None) => None,
        _ => return Err("--tls-cert and --tls-key go together".into()),
    };
    if http.is_none() && tls.is_some() {
        return Err("--tls-cert and --tls-key need --http".into());
    }
    Ok(Options {
        server: McpOptions {
            socket,
            target: Target { mode, project, session },
            http: http.map(|address| HttpOptions {
                address,
                tls,
                allow_plain: allow_plain_http,
                token: None,
                read_only_token: None,
            }),
        },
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
#[path = "tests/options.rs"]
mod tests;

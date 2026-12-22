//! The command line and the environment of the MCP server in [`acacia_editor_mcp`].

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;

use acacia_editor_mcp::{DEFAULT_HTTP_ADDRESS, HostMode, HttpOptions, McpOptions, Target, TlsFiles};
use clap::Args;

use crate::error::CliError;

/// Which editor to serve, and how agents reach it.
///
/// The bearer tokens of the HTTP transport come from the environment alone, so
/// they never show in a process listing: `ACACIA_EDITOR_MCP_HTTP_TOKEN` grants
/// full control and `ACACIA_EDITOR_MCP_HTTP_READ_TOKEN` grants reading only.
#[derive(Debug, Args)]
pub struct McpArgs {
    /// Kind of editor to reach: live or headless.
    #[arg(long, value_name = "MODE", value_parser = parse_host_mode)]
    host: HostMode,

    /// Project whose open editor to reach. When neither this nor --socket is
    /// given, ACACIA_EDITOR_MCP_PROJECT and ACACIA_EDITOR_MCP_SOCKET are used.
    #[arg(long, value_name = "PATH")]
    project: Option<PathBuf>,

    /// Editor control socket to reach; with --project, the editor behind it must
    /// have that project open.
    #[arg(long, value_name = "PATH")]
    socket: Option<PathBuf>,

    /// Editor session to reach when the project has more than one.
    #[arg(long, value_name = "ID")]
    session: Option<String>,

    /// Serve streamable HTTP instead of stdio, on loopback port 8422 when no
    /// address is given. ACACIA_EDITOR_MCP_HTTP does the same.
    #[arg(long, value_name = "ADDR:PORT", num_args = 0..=1, require_equals = true)]
    http: Option<Option<SocketAddr>>,

    /// PEM certificate chain that puts the HTTP transport behind TLS.
    #[arg(long, value_name = "PATH", requires = "tls_key")]
    tls_cert: Option<PathBuf>,

    /// PEM private key of the TLS certificate.
    #[arg(long, value_name = "PATH", requires = "tls_cert")]
    tls_key: Option<PathBuf>,

    /// Serve other machines without TLS, which sends the bearer token in the clear.
    #[arg(long)]
    allow_plain_http: bool,
}

fn parse_host_mode(value: &str) -> Result<HostMode, String> {
    match value {
        "live" => Ok(HostMode::Live),
        "headless" => Ok(HostMode::Headless),
        _ => Err(format!("unknown host '{value}'; expected live or headless")),
    }
}

/// What the environment asks this command to serve.
struct McpEnvironment {
    project: Option<PathBuf>,
    socket: Option<PathBuf>,
    /// The address to serve HTTP on. An empty one is the default address, so the
    /// transport can be selected without naming a port.
    http: Option<String>,
    token: Option<String>,
    read_only_token: Option<String>,
}

impl McpEnvironment {
    const PROJECT: &'static str = "ACACIA_EDITOR_MCP_PROJECT";
    const SOCKET: &'static str = "ACACIA_EDITOR_MCP_SOCKET";
    const HTTP: &'static str = "ACACIA_EDITOR_MCP_HTTP";
    const HTTP_TOKEN: &'static str = "ACACIA_EDITOR_MCP_HTTP_TOKEN";
    const HTTP_READ_TOKEN: &'static str = "ACACIA_EDITOR_MCP_HTTP_READ_TOKEN";

    /// Read the environment through `get`: `std::env::var_os` in the command, a
    /// closure in tests. An address or a token that is not UTF-8 counts as unset.
    fn read(get: impl Fn(&str) -> Option<OsString>) -> Self {
        let text = |name| get(name).and_then(|value| value.into_string().ok());
        Self {
            project: get(Self::PROJECT).map(PathBuf::from),
            socket: get(Self::SOCKET).map(PathBuf::from),
            http: text(Self::HTTP),
            token: text(Self::HTTP_TOKEN),
            read_only_token: text(Self::HTTP_READ_TOKEN),
        }
    }

    /// An address is honored as given, non-loopback ones included, and a bad one
    /// fails rather than falling back to a different one.
    fn http_address(&self) -> Result<Option<SocketAddr>, CliError> {
        match self.http.as_deref().map(str::trim) {
            None => Ok(None),
            Some("") => Ok(Some(DEFAULT_HTTP_ADDRESS)),
            Some(address) => address.parse().map(Some).map_err(|source| CliError::McpHttpAddress {
                variable: Self::HTTP,
                value: address.to_owned(),
                source,
            }),
        }
    }
}

/// Serve MCP until the client hangs up (stdio) or the listener fails (HTTP).
pub fn cmd_mcp(args: McpArgs) -> Result<(), CliError> {
    let environment = McpEnvironment::read(|name| std::env::var_os(name));
    acacia_editor_mcp::serve(server_options(args, environment)?).map_err(Into::into)
}

/// The command line names the editor before the environment does: when it gives a
/// project or a socket, the environment's are ignored.
fn server_options(args: McpArgs, environment: McpEnvironment) -> Result<McpOptions, CliError> {
    let address = match args.http {
        Some(address) => Some(address.unwrap_or(DEFAULT_HTTP_ADDRESS)),
        None => environment.http_address()?,
    };
    let (project, socket) = if args.project.is_none() && args.socket.is_none() {
        (environment.project, environment.socket)
    } else {
        (args.project, args.socket)
    };
    if project.is_none() && socket.is_none() {
        return Err(CliError::McpTargetMissing);
    }
    let tls = args
        .tls_cert
        .zip(args.tls_key)
        .map(|(cert, key)| TlsFiles { cert, key });
    if address.is_none() && tls.is_some() {
        return Err(CliError::McpTlsWithoutHttp);
    }
    Ok(McpOptions {
        socket,
        target: Target {
            mode: args.host,
            project,
            session: args.session,
        },
        http: address.map(|address| HttpOptions {
            address,
            tls,
            allow_plain: args.allow_plain_http,
            token: environment.token,
            read_only_token: environment.read_only_token,
        }),
    })
}

#[cfg(test)]
#[path = "tests/mcp/mod.rs"]
mod tests;

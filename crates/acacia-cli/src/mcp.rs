//! The command line and the environment of the MCP server in [`acacia_editor_mcp`],
//! and the answers it serves.

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::{PathBuf, absolute};
use std::sync::Arc;

use acacia_editor_client::EditorClient;
use acacia_editor_mcp::{DEFAULT_HTTP_ADDRESS, HttpOptions, TlsFiles, Transport};
use acacia_launcher::store::LauncherStore;
use clap::Args;

use crate::{error::CliError, route_commands, routes};
use host::RouteHost;
use jobs::HostedJobs;

mod host;
mod jobs;

/// Which project to serve, and how agents reach the server.
///
/// The bearer tokens of the HTTP transport come from the environment alone, so
/// they never show in a process listing: `ACACIA_EDITOR_MCP_HTTP_TOKEN` grants
/// full control and `ACACIA_EDITOR_MCP_HTTP_READ_TOKEN` grants reading only.
#[derive(Debug, Args)]
pub struct McpArgs {
    /// Project to work on, in the editor that has it open and in this process
    /// when none has. When neither this nor --socket is given,
    /// ACACIA_EDITOR_MCP_PROJECT and ACACIA_EDITOR_MCP_SOCKET are used.
    #[arg(long, value_name = "PATH")]
    project: Option<PathBuf>,

    /// Control socket of the one editor to reach, whichever project is open
    /// there; with --project, it must be that one.
    #[arg(long, value_name = "PATH")]
    socket: Option<PathBuf>,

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

/// What one server serves, and how it is reached.
struct ServerOptions {
    /// The socket of the one editor to use; without one, whichever has `project`
    /// open answers.
    socket: Option<PathBuf>,
    project: Option<PathBuf>,
    /// Selects the streamable HTTP transport; `None` keeps stdio.
    http: Option<HttpOptions>,
}

/// Serve MCP until the client hangs up (stdio), the listener fails (HTTP) or a
/// signal ends this process. The jobs it runs end with it. Launcher routes act on
/// `launcher`.
pub fn cmd_mcp(launcher: LauncherStore, args: McpArgs) -> Result<(), CliError> {
    let environment = McpEnvironment::read(|name| std::env::var_os(name));
    let mut options = server_options(args, environment)?;
    options.resolve_files()?;
    routes::load_registry();
    let project = options.project.as_deref().map(route_commands::enter).transpose()?;
    let jobs = Arc::new(HostedJobs::of(project.clone()));
    let ending = Arc::clone(&jobs);
    ctrlc::set_handler(move || {
        ending.close();
        std::process::exit(CliError::Cancelled.exit_code().into());
    })
    .map_err(|source| CliError::InterruptHandler { source })?;
    let host = RouteHost {
        editor: options
            .socket
            .map(|socket| EditorClient::targeted(socket, project.clone())),
        project,
        launcher,
        jobs: Arc::clone(&jobs),
    };
    let transport = match options.http {
        Some(http) => Transport::Http(http),
        // The routes this process runs print, and the client reads its answers
        // on the same stream.
        None => Transport::Stdio {
            input: acacia_process_supervisor::take_stdin()?,
            output: acacia_process_supervisor::take_stdout()?,
        },
    };
    let served = acacia_editor_mcp::serve(Arc::new(host), transport);
    jobs.close();
    served.map_err(Into::into)
}

impl ServerOptions {
    /// Name the files from the root, as the server works in the project folder.
    fn resolve_files(&mut self) -> Result<(), CliError> {
        let tls = self.http.as_mut().and_then(|http| http.tls.as_mut());
        let tls = tls.into_iter().flat_map(|tls| [&mut tls.cert, &mut tls.key]);
        for path in self.socket.iter_mut().chain(tls) {
            *path = absolute(&*path)?;
        }
        Ok(())
    }
}

/// The command line names the editor before the environment does: when it gives a
/// project or a socket, the environment's are ignored.
fn server_options(args: McpArgs, environment: McpEnvironment) -> Result<ServerOptions, CliError> {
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
    Ok(ServerOptions {
        socket,
        project,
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

//! What the command line and the environment select: which host, and whether
//! the streamable HTTP transport is served and where it binds.

use super::*;
use std::net::Ipv4Addr;

use clap::Parser;

#[derive(Parser)]
struct Mcp {
    #[command(flatten)]
    args: McpArgs,
}

/// What `acacia mcp` serves for these arguments and environment variables, or
/// why it refuses.
fn options(list: &[&str], environment: &[(&str, &str)]) -> Result<McpOptions, String> {
    let mcp = Mcp::try_parse_from([&["mcp"], list].concat()).map_err(|error| error.to_string())?;
    let environment = McpEnvironment::read(|name| {
        let (_, value) = environment.iter().find(|(variable, _)| *variable == name)?;
        Some(OsString::from(value))
    });
    server_options(mcp.args, environment).map_err(|error| error.to_string())
}

/// [`options`] for a live host on a socket.
fn live(list: &[&str], environment: &[(&str, &str)]) -> Result<McpOptions, String> {
    options(&[&["--host=live", "--socket=/host.sock"], list].concat(), environment)
}

/// Where [`live`] has the HTTP transport bind, if it selects it.
fn http_address(list: &[&str], environment: &[(&str, &str)]) -> Option<SocketAddr> {
    live(list, environment).unwrap().http.map(|http| http.address)
}

#[test]
fn host_mode_and_target_are_explicit() {
    let error = options(&["--socket=/host.sock"], &[]).err().unwrap();
    assert!(error.contains("--host"), "{error}");
    let error = options(&["--host", "headless"], &[]).err().unwrap();
    assert!(error.contains("--project") && error.contains("--socket"), "{error}");
    let options = options(
        &[
            "--host=headless",
            "--project=./game",
            "--session=known",
            "--http=127.0.0.1:0",
        ],
        &[],
    )
    .unwrap();
    assert_eq!(options.target.mode, HostMode::Headless);
    assert_eq!(options.target.project, Some(PathBuf::from("./game")));
    assert_eq!(options.target.session.as_deref(), Some("known"));
    assert_eq!(options.http.unwrap().address.port(), 0);
    assert!(options.socket.is_none());
}

#[test]
fn without_http_the_transport_stays_stdio() {
    assert_eq!(http_address(&[], &[]), None);
}

/// A transport that drives a live editor must not listen on every interface
/// just because it was switched on, so the address a bare `--http` picks is
/// loopback -- the environment form included.
#[test]
fn a_bare_http_flag_binds_loopback() {
    assert!(
        DEFAULT_HTTP_ADDRESS.ip().is_loopback(),
        "{DEFAULT_HTTP_ADDRESS} is not a loopback address"
    );
    assert_eq!(http_address(&["--http"], &[]), Some(DEFAULT_HTTP_ADDRESS));
    assert_eq!(
        http_address(&[], &[(McpEnvironment::HTTP, "")]),
        Some(DEFAULT_HTTP_ADDRESS)
    );
}

/// An address that was asked for is used as asked for, including one no
/// loopback default would ever choose: reaching the editor from another machine
/// is the point of this transport.
#[test]
fn an_explicit_http_address_is_honored() {
    assert_eq!(
        http_address(&["--http=0.0.0.0:9123"], &[]),
        Some(SocketAddr::from(([0, 0, 0, 0], 9123)))
    );
    assert_eq!(
        http_address(&[], &[(McpEnvironment::HTTP, " 192.168.4.7:1234 ")]),
        Some(SocketAddr::from(([192, 168, 4, 7], 1234)))
    );
    assert_eq!(
        http_address(&["--http=127.0.0.1:1"], &[(McpEnvironment::HTTP, "0.0.0.0:2")]),
        Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 1)))
    );
}

#[test]
fn tls_and_plain_http_reach_the_transport_only_when_asked_for() {
    let http = |list: &[&str]| live(list, &[]).unwrap().http.unwrap();
    let tls = http(&["--http", "--tls-cert=/cert.pem", "--tls-key=/key.pem"]);
    assert_eq!(
        tls.tls,
        Some(TlsFiles {
            cert: "/cert.pem".into(),
            key: "/key.pem".into(),
        })
    );
    assert!(!tls.allow_plain);
    let plain = http(&["--http", "--allow-plain-http"]);
    assert_eq!(plain.tls, None);
    assert!(plain.allow_plain);
}

#[test]
fn tls_needs_both_its_files_and_the_http_transport() {
    for list in [
        &["--http", "--tls-cert=/cert.pem"][..],
        &["--http", "--tls-key=/key.pem"],
        &["--tls-cert=/cert.pem", "--tls-key=/key.pem"],
    ] {
        let error = live(list, &[]).err().unwrap();
        assert!(error.contains("--tls-"), "{error}");
    }
}

/// The tokens come from the environment alone, each under its own name: a flag
/// would show them in a process listing.
#[test]
fn the_tokens_come_from_the_environment() {
    let http = live(
        &["--http"],
        &[
            (McpEnvironment::HTTP_TOKEN, "full"),
            (McpEnvironment::HTTP_READ_TOKEN, "read"),
        ],
    )
    .unwrap()
    .http
    .unwrap();
    assert_eq!(http.token.as_deref(), Some("full"));
    assert_eq!(http.read_only_token.as_deref(), Some("read"));

    let http = live(&["--http"], &[]).unwrap().http.unwrap();
    assert_eq!(http.token, None);
    assert_eq!(http.read_only_token, None);
}

#[test]
fn the_socket_comes_from_the_flag_then_the_environment() {
    let separate = options(&["--host", "live", "--socket", "/one.sock"], &[]).unwrap();
    assert_eq!(separate.socket, Some(PathBuf::from("/one.sock")));
    let joined = options(&["--host=live", "--socket=/two.sock"], &[]).unwrap();
    assert_eq!(joined.socket, Some(PathBuf::from("/two.sock")));
    let environment = options(
        &["--host", "live"],
        &[(McpEnvironment::SOCKET, "/three.sock"), (McpEnvironment::HTTP, "")],
    )
    .unwrap();
    assert_eq!(environment.socket, Some(PathBuf::from("/three.sock")));
    assert_eq!(environment.http.unwrap().address, DEFAULT_HTTP_ADDRESS);
    let both = options(
        &["--host=live", "--socket=/flag.sock"],
        &[(McpEnvironment::SOCKET, "/env.sock")],
    )
    .unwrap();
    assert_eq!(both.socket, Some(PathBuf::from("/flag.sock")));
}

#[test]
fn the_project_comes_from_the_flag_then_the_environment() {
    let separate = options(&["--host", "live", "--project", "/one"], &[]).unwrap();
    assert_eq!(separate.target.project, Some(PathBuf::from("/one")));
    let joined = options(&["--host=live", "--project=/two"], &[]).unwrap();
    assert_eq!(joined.target.project, Some(PathBuf::from("/two")));
    let environment = options(&["--host=live"], &[(McpEnvironment::PROJECT, "/three")]).unwrap();
    assert_eq!(environment.target.project, Some(PathBuf::from("/three")));
}

/// A project and a socket together pin a session to the project it must have
/// open, but the environment's choice never mixes with the command line's.
#[test]
fn the_command_line_replaces_the_environments_whole_target() {
    let pinned = options(&["--host=live", "--project=/game", "--socket=/flag.sock"], &[]).unwrap();
    assert_eq!(pinned.target.project, Some(PathBuf::from("/game")));
    assert_eq!(pinned.socket, Some(PathBuf::from("/flag.sock")));

    let environment = [
        (McpEnvironment::PROJECT, "/env-project"),
        (McpEnvironment::SOCKET, "/env.sock"),
    ];
    let socket_flag = options(&["--host=live", "--socket=/flag.sock"], &environment).unwrap();
    assert_eq!(socket_flag.socket, Some(PathBuf::from("/flag.sock")));
    assert_eq!(socket_flag.target.project, None);
    let project_flag = options(&["--host=live", "--project=/flag"], &environment).unwrap();
    assert_eq!(project_flag.target.project, Some(PathBuf::from("/flag")));
    assert_eq!(project_flag.socket, None);
}

/// A mistyped transport flag has to fail rather than silently serve stdio.
#[test]
fn a_bad_address_or_unknown_argument_is_refused() {
    for (list, named) in [
        (&["--http=nope"][..], "nope"),
        (&["--htp"], "--htp"),
        (&["--allow-plain-http=yes"], "--allow-plain-http"),
    ] {
        let error = live(list, &[]).err().unwrap();
        assert!(error.contains(named), "{error}");
    }
    let error = live(&[], &[(McpEnvironment::HTTP, "nope")]).err().unwrap();
    assert!(
        error.contains(McpEnvironment::HTTP) && error.contains("nope"),
        "{error}"
    );
    assert!(options(&["--host=live", "--socket"], &[]).is_err());
    assert!(options(&["--host=live", "--project"], &[]).is_err());
    let error = options(&["--host=wrong", "--socket=x"], &[]).err().unwrap();
    assert!(error.contains("expected live or headless"), "{error}");
}

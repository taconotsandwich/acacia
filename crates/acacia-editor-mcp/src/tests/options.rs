//! What the command line and the environment select: which host, and whether
//! the streamable HTTP transport is served and where it binds.

use super::*;
use std::net::Ipv4Addr;

fn arguments(list: &[&str]) -> Vec<String> {
    list.iter().map(|argument| argument.to_string()).collect()
}

/// `parse_options` for a live host on a socket, with nothing in the environment
/// but the HTTP variable.
fn parse(list: &[&str], http_env: Option<&str>) -> Result<Options, String> {
    let mut all = arguments(&["--host=live", "--socket=/host.sock"]);
    all.extend(arguments(list));
    parse_options(all, None, None, http_env.map(str::to_string))
}

/// Where [`parse`] has the HTTP transport bind, if it selects it.
fn http_address(list: &[&str], http_env: Option<&str>) -> Option<SocketAddr> {
    parse(list, http_env).unwrap().server.http.map(|http| http.address)
}

#[test]
fn host_mode_and_target_are_explicit() {
    assert!(parse_options(Vec::new(), None, None, None).is_err());
    assert!(parse_options(arguments(&["--host", "headless"]), None, None, None).is_err());
    let options = parse_options(
        arguments(&[
            "--host=headless",
            "--project=./game",
            "--session=known",
            "--http=127.0.0.1:0",
        ]),
        None,
        None,
        None,
    )
    .unwrap()
    .server;
    assert_eq!(options.target.mode, HostMode::Headless);
    assert_eq!(options.target.project, Some(PathBuf::from("./game")));
    assert_eq!(options.target.session.as_deref(), Some("known"));
    assert_eq!(options.http.unwrap().address.port(), 0);
    assert!(options.socket.is_none());
}

#[test]
fn without_http_the_transport_stays_stdio() {
    assert!(parse(&[], None).unwrap().server.http.is_none());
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
    assert_eq!(http_address(&["--http"], None), Some(DEFAULT_HTTP_ADDRESS));
    assert_eq!(http_address(&[], Some("")), Some(DEFAULT_HTTP_ADDRESS));
}

/// An address that was asked for is used as asked for, including one no
/// loopback default would ever choose: reaching the editor from another machine
/// is the point of this transport.
#[test]
fn an_explicit_http_address_is_honored() {
    assert_eq!(
        http_address(&["--http=0.0.0.0:9123"], None),
        Some(SocketAddr::from(([0, 0, 0, 0], 9123)))
    );
    assert_eq!(
        http_address(&[], Some("192.168.4.7:1234")),
        Some(SocketAddr::from(([192, 168, 4, 7], 1234)))
    );
    assert_eq!(
        http_address(&["--http=127.0.0.1:1"], Some("0.0.0.0:2")),
        Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 1)))
    );
}

#[test]
fn tls_and_plain_http_reach_the_transport_only_when_asked_for() {
    let http = |list: &[&str]| parse(list, None).unwrap().server.http.unwrap();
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
        let error = parse(list, None).err().unwrap();
        assert!(error.contains("--tls-"), "{error}");
    }
}

#[test]
fn the_socket_comes_from_the_flag_then_the_environment() {
    let host = ["--host", "live"];
    let separate = parse_options(
        arguments(&["--host", "live", "--socket", "/one.sock"]),
        None,
        None,
        None,
    )
    .unwrap()
    .server;
    assert_eq!(separate.socket, Some(PathBuf::from("/one.sock")));
    let joined = parse_options(arguments(&["--host=live", "--socket=/two.sock"]), None, None, None)
        .unwrap()
        .server;
    assert_eq!(joined.socket, Some(PathBuf::from("/two.sock")));
    let environment = parse_options(
        arguments(&host),
        None,
        Some(OsString::from("/three.sock")),
        Some(String::new()),
    )
    .unwrap()
    .server;
    assert_eq!(environment.socket, Some(PathBuf::from("/three.sock")));
    assert_eq!(environment.http.unwrap().address, DEFAULT_HTTP_ADDRESS);
    let both = parse_options(
        arguments(&["--host=live", "--socket=/flag.sock"]),
        None,
        Some(OsString::from("/env.sock")),
        None,
    )
    .unwrap()
    .server;
    assert_eq!(both.socket, Some(PathBuf::from("/flag.sock")));
}

#[test]
fn the_project_comes_from_the_flag_then_the_environment() {
    let separate = parse_options(arguments(&["--host", "live", "--project", "/one"]), None, None, None)
        .unwrap()
        .server;
    assert_eq!(separate.target.project, Some(PathBuf::from("/one")));
    let joined = parse_options(arguments(&["--host=live", "--project=/two"]), None, None, None)
        .unwrap()
        .server;
    assert_eq!(joined.target.project, Some(PathBuf::from("/two")));
    let environment = parse_options(arguments(&["--host=live"]), Some(OsString::from("/three")), None, None)
        .unwrap()
        .server;
    assert_eq!(environment.target.project, Some(PathBuf::from("/three")));
}

/// A project and a socket together pin a session to the project it must have
/// open, but the environment's choice never mixes with the command line's.
#[test]
fn the_command_line_replaces_the_environments_whole_target() {
    let pinned = parse_options(
        arguments(&["--host=live", "--project=/game", "--socket=/flag.sock"]),
        None,
        None,
        None,
    )
    .unwrap()
    .server;
    assert_eq!(pinned.target.project, Some(PathBuf::from("/game")));
    assert_eq!(pinned.socket, Some(PathBuf::from("/flag.sock")));

    let flag_over_environment = parse_options(
        arguments(&["--host=live", "--socket=/flag.sock"]),
        Some(OsString::from("/env-project")),
        Some(OsString::from("/env.sock")),
        None,
    )
    .unwrap()
    .server;
    assert_eq!(flag_over_environment.socket, Some(PathBuf::from("/flag.sock")));
    assert_eq!(flag_over_environment.target.project, None);
}

/// A mistyped transport flag has to fail rather than silently serve stdio.
#[test]
fn a_bad_address_or_unknown_argument_is_refused() {
    assert!(parse(&["--http=nope"], None).is_err());
    assert!(parse(&[], Some("nope")).is_err());
    assert!(parse(&["--htp"], None).is_err());
    assert!(parse(&["--socket"], None).is_err());
    assert!(parse(&["--project"], None).is_err());
    assert!(parse(&["--trace-out"], None).is_err());
    assert!(parse_options(arguments(&["--host=wrong", "--socket=x"]), None, None, None).is_err());
}

#[test]
fn trace_out_option_parses_both_separate_and_equals_forms() {
    assert_eq!(
        parse(&["--trace-out", "/tmp/mcp.trace.json"], None).unwrap().trace_out,
        Some(PathBuf::from("/tmp/mcp.trace.json"))
    );
    assert_eq!(
        parse(&["--trace-out=/tmp/mcp2.trace.json"], None).unwrap().trace_out,
        Some(PathBuf::from("/tmp/mcp2.trace.json"))
    );
}

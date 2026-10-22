//! What the command line and the environment select: which editor socket, and
//! whether the streamable HTTP transport is served and where it binds.

use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use crate::{parse_options, DEFAULT_HTTP_ADDR};

fn arguments(list: &[&str]) -> Vec<String> {
    list.iter().map(|argument| argument.to_string()).collect()
}

#[test]
fn without_http_the_transport_stays_stdio() {
    let options = parse_options(arguments(&[]), None, None).unwrap();
    assert_eq!(options.http, None);
    assert_eq!(
        options.socket,
        acacia_paths::runtime::editor_control_socket(),
        "without a flag or the environment, the socket is the one a bare --serve opens"
    );
}

/// A transport that drives a live editor must not listen on every interface
/// just because it was switched on, so the address a bare `--http` picks is
/// loopback -- the environment form included.
#[test]
fn a_bare_http_flag_binds_loopback() {
    assert!(
        DEFAULT_HTTP_ADDR.ip().is_loopback(),
        "{DEFAULT_HTTP_ADDR} is not a loopback address"
    );
    let flag = parse_options(arguments(&["--http"]), None, None).unwrap();
    assert_eq!(flag.http, Some(DEFAULT_HTTP_ADDR));
    let environment = parse_options(arguments(&[]), None, Some(String::new())).unwrap();
    assert_eq!(environment.http, Some(DEFAULT_HTTP_ADDR));
}

/// An address that was asked for is used as asked for, including one no
/// loopback default would ever choose: reaching the editor from another machine
/// is the point of this transport.
#[test]
fn an_explicit_http_address_is_honored() {
    let every_interface = parse_options(arguments(&["--http=0.0.0.0:9123"]), None, None).unwrap();
    assert_eq!(
        every_interface.http,
        Some(SocketAddr::from(([0, 0, 0, 0], 9123)))
    );
    let environment =
        parse_options(arguments(&[]), None, Some("192.168.4.7:1234".to_string())).unwrap();
    assert_eq!(
        environment.http,
        Some(SocketAddr::from(([192, 168, 4, 7], 1234)))
    );
    let both = parse_options(
        arguments(&["--http=127.0.0.1:1"]),
        None,
        Some("0.0.0.0:2".to_string()),
    )
    .unwrap();
    assert_eq!(both.http, Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 1))));
}

#[test]
fn the_socket_comes_from_the_flag_then_the_environment() {
    let separate = parse_options(arguments(&["--socket", "/one.sock"]), None, None).unwrap();
    assert_eq!(separate.socket, PathBuf::from("/one.sock"));
    let joined = parse_options(arguments(&["--socket=/two.sock"]), None, None).unwrap();
    assert_eq!(joined.socket, PathBuf::from("/two.sock"));
    let environment =
        parse_options(arguments(&[]), Some(OsString::from("/three.sock")), None).unwrap();
    assert_eq!(environment.socket, PathBuf::from("/three.sock"));
    let both = parse_options(
        arguments(&["--socket=/flag.sock"]),
        Some(OsString::from("/env.sock")),
        None,
    )
    .unwrap();
    assert_eq!(both.socket, PathBuf::from("/flag.sock"));
}

/// A mistyped transport flag has to fail rather than silently serve stdio.
#[test]
fn a_bad_address_or_unknown_argument_is_refused() {
    assert!(parse_options(arguments(&["--http=nope"]), None, None).is_err());
    assert!(parse_options(arguments(&[]), None, Some("nope".to_string())).is_err());
    assert!(parse_options(arguments(&["--htp"]), None, None).is_err());
    assert!(parse_options(arguments(&["--socket"]), None, None).is_err());
}

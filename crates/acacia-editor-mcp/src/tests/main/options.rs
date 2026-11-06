//! What the command line and the environment select: which editor, and
//! whether the streamable HTTP transport is served and where it binds.

use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};

use crate::proxy::EditorTarget;
use crate::{DEFAULT_HTTP_ADDR, parse_options};

fn arguments(list: &[&str]) -> Vec<String> {
    list.iter().map(|argument| argument.to_string()).collect()
}

/// `parse_options` with nothing in the environment but the HTTP variable.
fn parse(list: &[&str], http_env: Option<&str>) -> Result<crate::Options, String> {
    parse_options(arguments(list), None, None, http_env.map(str::to_string))
}

fn socket(path: &str) -> EditorTarget {
    EditorTarget::Socket(PathBuf::from(path))
}

fn project_socket(project: &Path) -> EditorTarget {
    EditorTarget::Socket(acacia_paths::runtime::editor_control_socket(project))
}

#[test]
fn without_http_the_transport_stays_stdio() {
    let options = parse(&[], None).unwrap();
    assert_eq!(options.http, None);
    assert_eq!(
        options.editor,
        EditorTarget::OnlyEditorIn(acacia_paths::runtime::runtime_dir()),
        "without a flag or the environment, calls go to the only editor serving"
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
    assert_eq!(
        parse(&["--http"], None).unwrap().http,
        Some(DEFAULT_HTTP_ADDR)
    );
    assert_eq!(parse(&[], Some("")).unwrap().http, Some(DEFAULT_HTTP_ADDR));
}

/// An address that was asked for is used as asked for, including one no
/// loopback default would ever choose: reaching the editor from another machine
/// is the point of this transport.
#[test]
fn an_explicit_http_address_is_honored() {
    assert_eq!(
        parse(&["--http=0.0.0.0:9123"], None).unwrap().http,
        Some(SocketAddr::from(([0, 0, 0, 0], 9123)))
    );
    assert_eq!(
        parse(&[], Some("192.168.4.7:1234")).unwrap().http,
        Some(SocketAddr::from(([192, 168, 4, 7], 1234)))
    );
    assert_eq!(
        parse(&["--http=127.0.0.1:1"], Some("0.0.0.0:2"))
            .unwrap()
            .http,
        Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 1)))
    );
}

#[test]
fn the_socket_comes_from_the_flag_then_the_environment() {
    assert_eq!(
        parse(&["--socket", "/one.sock"], None).unwrap().editor,
        socket("/one.sock")
    );
    assert_eq!(
        parse(&["--socket=/two.sock"], None).unwrap().editor,
        socket("/two.sock")
    );
    let environment = parse_options(
        arguments(&[]),
        None,
        Some(OsString::from("/three.sock")),
        None,
    )
    .unwrap();
    assert_eq!(environment.editor, socket("/three.sock"));
    let both = parse_options(
        arguments(&["--socket=/flag.sock"]),
        None,
        Some(OsString::from("/env.sock")),
        None,
    )
    .unwrap();
    assert_eq!(both.editor, socket("/flag.sock"));
}

#[test]
fn a_project_names_the_socket_its_editor_opens() {
    let project = tempfile::tempdir().unwrap();
    let path = project.path().to_str().unwrap();

    assert_eq!(
        parse(&["--project", path], None).unwrap().editor,
        project_socket(project.path())
    );
    assert_eq!(
        parse(&[&format!("--project={path}")], None).unwrap().editor,
        project_socket(project.path())
    );
    let environment =
        parse_options(arguments(&[]), Some(OsString::from(path)), None, None).unwrap();
    assert_eq!(environment.editor, project_socket(project.path()));
}

/// The command line outranks the environment, but one source naming the
/// editor twice over is a mistake to report, not a tie to break.
#[test]
fn a_project_and_a_socket_from_one_source_are_refused() {
    let project = tempfile::tempdir().unwrap();
    let path = project.path().to_str().unwrap();

    assert!(parse(&["--project", path, "--socket=/one.sock"], None).is_err());
    assert!(
        parse_options(
            arguments(&[]),
            Some(OsString::from(path)),
            Some(OsString::from("/env.sock")),
            None,
        )
        .is_err()
    );
    let flag_over_environment = parse_options(
        arguments(&["--socket=/flag.sock"]),
        Some(OsString::from(path)),
        None,
        None,
    )
    .unwrap();
    assert_eq!(flag_over_environment.editor, socket("/flag.sock"));
}

/// A mistyped transport flag has to fail rather than silently serve stdio.
#[test]
fn a_bad_address_or_unknown_argument_is_refused() {
    assert!(parse(&["--http=nope"], None).is_err());
    assert!(parse(&[], Some("nope")).is_err());
    assert!(parse(&["--htp"], None).is_err());
    assert!(parse(&["--socket"], None).is_err());
    assert!(parse(&["--project"], None).is_err());
}

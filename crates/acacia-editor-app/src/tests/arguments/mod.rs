use super::*;

fn parse(args: &[&str]) -> Result<EditorArguments, EditorArgsError> {
    EditorArguments::parse(args.iter().map(OsString::from))
}

#[cfg(unix)]
#[test]
fn endpoint_options_do_not_become_the_project_path() {
    for args in [
        ["--serve=/tmp/editor.sock", "/projects/game"],
        ["/projects/game", "--serve=/tmp/editor.sock"],
    ] {
        let parsed = parse(&args).unwrap();
        assert_eq!(parsed.project, Some("/projects/game".into()));
        assert_eq!(parsed.serve, Some(ControlSocket::At("/tmp/editor.sock".into())));
    }
}

#[cfg(unix)]
#[test]
fn a_bare_serve_asks_for_the_default_socket_and_leaves_the_next_argument_alone() {
    let parsed = parse(&["--serve", "/projects/game"]).unwrap();

    assert_eq!(parsed.serve, Some(ControlSocket::Default));
    assert_eq!(parsed.project, Some("/projects/game".into()));
}

#[test]
fn an_empty_or_repeated_serve_is_refused() {
    assert!(parse(&["--serve="]).is_err());
    assert!(parse(&["--serve", "--serve=/tmp/editor.sock"]).is_err());
    assert!(parse(&["--served"]).is_err());
}

#[test]
fn project_arguments_without_control_are_available_on_every_platform() {
    let parsed = parse(&["/projects/game"]).unwrap();
    assert_eq!(parsed.project, Some("/projects/game".into()));
    assert_eq!(parsed.serve, None);

    let parsed = parse(&["--", "-game"]).unwrap();
    assert_eq!(parsed.project, Some("-game".into()));
    assert_eq!(parsed.serve, None);
}

#[cfg(not(unix))]
#[test]
fn control_endpoints_require_unix_domain_sockets() {
    for args in [
        ["--serve", "/projects/game"],
        ["/projects/game", "--serve=/tmp/editor.sock"],
    ] {
        assert_eq!(
            parse(&args).err().map(|error| error.to_string()).as_deref(),
            Some("--serve requires Unix-domain sockets, which are unavailable on this platform")
        );
    }
}

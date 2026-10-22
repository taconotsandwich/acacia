use super::*;

fn parse(args: &[&str]) -> Result<EditorArguments, String> {
    EditorArguments::parse(args.iter().map(OsString::from))
}

#[test]
fn endpoint_options_do_not_become_the_project_path() {
    for args in [
        ["--serve=/tmp/editor.sock", "/projects/game"],
        ["/projects/game", "--serve=/tmp/editor.sock"],
    ] {
        let parsed = parse(&args).unwrap();
        assert_eq!(parsed.project, Some("/projects/game".into()));
        assert_eq!(
            parsed.serve,
            Some(ControlSocket::At("/tmp/editor.sock".into()))
        );
    }
    let parsed = parse(&["--", "-game"]).unwrap();
    assert_eq!(parsed.project, Some("-game".into()));
    assert_eq!(parsed.serve, None);
}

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

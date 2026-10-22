use super::*;

#[test]
fn endpoint_options_do_not_become_the_project_path() {
    for args in [
        ["--serve", "/tmp/editor.sock", "/projects/game"],
        ["/projects/game", "--serve", "/tmp/editor.sock"],
    ] {
        let parsed = EditorArguments::parse(args.map(OsString::from)).unwrap();
        assert_eq!(parsed.project, Some("/projects/game".into()));
        assert_eq!(parsed.serve, Some("/tmp/editor.sock".into()));
    }
    let parsed = EditorArguments::parse(["--", "-game"].map(OsString::from)).unwrap();
    assert_eq!(parsed.project, Some("-game".into()));
    assert!(EditorArguments::parse(["--serve"].map(OsString::from)).is_err());
}

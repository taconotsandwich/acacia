#[test]
fn parses_actions_options() {
    let options = ActionOptions::parse(vec!["--coverage".into(), "--json".into()]).unwrap();
    assert!(options.coverage);
    assert!(options.json);

    let help = ActionOptions::parse(vec!["--help".into()]).unwrap();
    assert!(help.help);

    let error = ActionOptions::parse(vec!["--bad".into()]).unwrap_err();
    assert_eq!(error, "check actions: unexpected argument '--bad' found");
    assert!(!error.contains("Usage:"));
    assert!(ActionOptions::parse(vec!["--help".into(), "--bad".into()]).is_err());
}

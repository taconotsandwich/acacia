fn selection_filter_steps() -> Vec<Step> {
    vec![
        Step::command("filter.alpha", "alpha", "true", Vec::new()),
        Step::command(
            "breadth.acacia-import-protocol",
            "import protocol",
            "true",
            Vec::new(),
        ),
    ]
}

#[test]
fn unmatched_only_filter_fails_and_names_value() {
    let unmatched = "ui.mac-native-editor-smoke";
    let error = filter_steps(
        selection_filter_steps(),
        &["filter.alpha".into(), unmatched.into()],
        &[],
    )
    .unwrap_err();

    assert!(error.contains(&format!("--only={unmatched}")), "{error}");
}

#[test]
fn unmatched_skip_filter_fails_and_names_value() {
    let unmatched = "filter.missing";
    let error = filter_steps(
        selection_filter_steps(),
        &[],
        &["filter.alpha".into(), unmatched.into()],
    )
    .unwrap_err();

    assert!(error.contains(&format!("--skip={unmatched}")), "{error}");
}

#[test]
fn matched_family_prefix_still_selects_steps() {
    let selected = filter_steps(
        selection_filter_steps(),
        &["breadth.acacia-import".into()],
        &[],
    )
    .unwrap();

    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].id.as_str(), "breadth.acacia-import-protocol");
}

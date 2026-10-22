use super::*;

#[test]
fn malformed_toml_is_reported_as_an_issue() {
    for source in ["[overrides", "[overrides]\nkey =", "42", "[]"] {
        let (entries, issues) = decode(source);
        assert!(entries.is_empty());
        assert!(!issues.is_empty(), "{source:?}");
        assert!(issues.iter().all(|issue| !issue.reason.is_empty()));
    }
}

#[test]
fn schema_errors_are_issues_and_an_empty_override_table_is_valid() {
    for source in [
        "",
        "overrides = []",
        "overrides = 'wrong'",
        "unexpected = 1",
    ] {
        let (entries, issues) = decode(source);
        assert!(entries.is_empty());
        assert!(!issues.is_empty(), "{source:?}");
    }
    assert_eq!(decode("[overrides]\n"), (Vec::new(), Vec::new()));

    let (entries, issues) =
        decode("extra = true\n[overrides]\n\"Gameplay/Jump@#0\" = \"Keyboard/Space\"\n");
    assert_eq!(
        entries,
        vec![("Gameplay/Jump@#0".into(), "Keyboard/Space".into())]
    );
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].key, "extra");
}

#[test]
fn valid_entries_survive_invalid_keys_values_and_paths() {
    let (entries, issues) = decode(
        r#"
[overrides]
"Gameplay/Jump@KeyboardMouse#primary" = "Keyboard/Enter"
"Gameplay/Move@KeyboardMouse#0.Up" = "Keyboard/KeyI"
"Gameplay/Fire@Gamepad#0" = 3
"Gameplay/Aim@Gamepad#0" = "Gamepad"
"broken" = "Keyboard/Space"
"Gameplay/Move@Gamepad#0.Sideways" = "Gamepad/LeftStick"
"Gameplay/Menu@#0" = { path = "Keyboard/Escape" }
"Gameplay/Duck@#0" = "Keyboard//ControlLeft"
"#,
    );
    assert_eq!(
        entries,
        vec![
            (
                "Gameplay/Jump@KeyboardMouse#primary".into(),
                "Keyboard/Enter".into()
            ),
            (
                "Gameplay/Move@KeyboardMouse#0.Up".into(),
                "Keyboard/KeyI".into()
            ),
        ]
    );
    let issue_keys: Vec<_> = issues.iter().map(|issue| issue.key.as_str()).collect();
    assert_eq!(
        issue_keys,
        [
            "Gameplay/Aim@Gamepad#0",
            "Gameplay/Duck@#0",
            "Gameplay/Fire@Gamepad#0",
            "Gameplay/Menu@#0",
            "Gameplay/Move@Gamepad#0.Sideways",
            "broken",
        ]
    );
}

#[test]
fn key_shape_validates_parts_without_restricting_slash_ids_or_punctuated_prefixes() {
    let valid = BTreeMap::from([
        (
            "Gameplay/Move@#right/alternate.Up".into(),
            "Vendor/part/control".into(),
        ),
        (
            "Gameplay/Move@Gamepad#右/左".into(),
            "Unknown/Control".into(),
        ),
        (
            "Gameplay#Layer@Keyboard@Mouse#primary".into(),
            "Keyboard/Enter".into(),
        ),
    ]);
    let (decoded, issues) = decode(&encode(&valid));
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(decoded.into_iter().collect::<BTreeMap<_, _>>(), valid);

    for key in [
        "Gameplay/Jump#0",
        "@#0",
        "Gameplay/Jump@#",
        "Gameplay/Jump@#.Up",
        "Gameplay/Jump@#0.Unknown",
        "Gameplay/Jump@#0.None",
        "Gameplay/Jump@#0.Up.Down",
        "Gameplay/Jump@#_binding",
        "Gameplay/Jump@#binding@bad",
        "Gameplay/Jump@#4294967296",
        "Gameplay/Jump@#+1",
        "Gameplay/Jump@#-1",
    ] {
        let encoded = encode(&BTreeMap::from([(key.to_owned(), "Keyboard/Space".into())]));
        let (decoded, issues) = decode(&encoded);
        assert!(decoded.is_empty(), "{key}");
        assert_eq!(issues.len(), 1, "{key}");
        assert_eq!(issues[0].key, key);
    }
}

#[test]
fn paths_need_nonempty_layout_and_control_parts_without_known_layout_checks() {
    for path in [
        "",
        "   ",
        "Keyboard",
        "/Space",
        "Keyboard/",
        " /Space",
        "Keyboard/ ",
        "A//B",
    ] {
        let encoded = encode(&BTreeMap::from([(
            "Gameplay/Jump@#0".into(),
            path.to_owned(),
        )]));
        let (decoded, issues) = decode(&encoded);
        assert!(decoded.is_empty(), "{path:?}");
        assert_eq!(issues.len(), 1, "{path:?}");
    }
    for path in [
        "Unknown/Control",
        "Vendor/part/control",
        "Custom/control with spaces",
    ] {
        let encoded = encode(&BTreeMap::from([(
            "Gameplay/Jump@#0".into(),
            path.to_owned(),
        )]));
        let (decoded, issues) = decode(&encoded);
        assert!(issues.is_empty(), "{path:?}: {issues:?}");
        assert_eq!(decoded, vec![("Gameplay/Jump@#0".into(), path.to_owned())]);
    }
}

#[test]
fn unicode_quotes_backslashes_and_control_characters_round_trip() {
    let entries = BTreeMap::from([(
        "遊戲/\"跳\\躍\n@Scheme\t#main/\"\\段.Up".into(),
        "自訂/quote\"slash\\tab\tline\n\u{0007}".into(),
    )]);
    let encoded = encode(&entries);
    assert!(encoded.contains("\\\""));
    assert!(encoded.contains("\\\\"));
    assert!(encoded.contains("\\n"));
    assert!(encoded.contains("\\u0007"));
    let (decoded, issues) = decode(&encoded);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(decoded.into_iter().collect::<BTreeMap<_, _>>(), entries);
}

#[test]
fn encoding_uses_sorted_quoted_keys_and_has_a_stable_empty_form() {
    let mut entries = BTreeMap::new();
    entries.insert("Z/Jump@#primary".into(), "Mouse/Left".into());
    entries.insert("A/Jump@#0".into(), "Keyboard/Space".into());
    assert_eq!(
        encode(&entries),
        "[overrides]\n\"A/Jump@#0\" = \"Keyboard/Space\"\n\"Z/Jump@#primary\" = \"Mouse/Left\"\n"
    );
    assert_eq!(encode(&BTreeMap::new()), "[overrides]\n");
}

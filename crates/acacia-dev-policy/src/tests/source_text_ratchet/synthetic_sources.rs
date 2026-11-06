use super::*;

#[test]
fn ratchet_rejects_new_files_and_call_sites_but_allows_shrink() {
    let baseline = [
        ("crates/example/src/tests.rs", "first_contract"),
        ("crates/example/src/tests.rs", "second_contract"),
    ];
    assert!(violations_against(&baseline, &baseline).is_empty());
    assert!(violations_against(&baseline, &baseline[..1]).is_empty());
    assert_eq!(
        violations_against(
            &baseline,
            &[
                ("crates/example/src/tests.rs", "first_contract"),
                ("crates/example/src/tests.rs", "replacement_contract"),
                ("crates/new/src/tests.rs", "new_file_contract"),
            ],
        ),
        [
            RatchetViolation {
                path: "crates/example/src/tests.rs".to_string(),
                test: "replacement_contract".to_string(),
            },
            RatchetViolation {
                path: "crates/new/src/tests.rs".to_string(),
                test: "new_file_contract".to_string(),
            },
        ]
    );
}

#[test]
fn source_classifier_negative_control_rejects_an_added_file() {
    let baseline = [("crates/legacy/src/lib.rs", "legacy_contract")];
    let shrunk = inventory_from_sources(&[(
        "crates/legacy/src/lib.rs",
        r#"
#[test]
fn behavioral_replacement() {
    assert_eq!(2 + 2, 4);
}
"#,
    )])
    .unwrap();
    assert!(violations_against(&baseline, &shrunk).is_empty());

    let mutated = inventory_from_sources(&[
        (
            "crates/legacy/src/lib.rs",
            r#"
#[test]
fn legacy_contract() {
    let source = include_str!("old.rs");
    assert!(!source.is_empty());
}
"#,
        ),
        (
            "crates/new/src/lib.rs",
            r#"
#[test]
fn added_source_contract() {
    let source = include_str!("new.rs");
    assert!(!source.is_empty());
}
"#,
        ),
    ])
    .unwrap();

    assert_eq!(
        violations_against(&baseline, &mutated),
        [RatchetViolation {
            path: "crates/new/src/lib.rs".to_string(),
            test: "added_source_contract".to_string(),
        }]
    );
}

#[test]
fn inventory_follows_helpers_but_not_unrelated_tests() {
    let sources = [
        (
            "crates/example/src/lib.rs",
            r#"
fn ui_source() -> &'static str {
    include_str!("panel.slint")
}

#[cfg(test)]
mod tests {
    #[test]
    fn source_contract() {
        assert!(super::ui_source().contains("callback"));
    }

    #[test]
    fn behavioral_contract() {
        assert_eq!(2 + 2, 4);
    }
}
"#,
        ),
        (
            "crates/other/src/lib.rs",
            r#"
const ROOT_SOURCE: &str = include_str!("root.rs");

#[test]
fn direct_source_contract() {
    assert!(!include_str!("main.rs").is_empty());
}

#[test]
fn constant_source_contract() {
    assert!(!ROOT_SOURCE.is_empty());
}
"#,
        ),
    ];

    assert_eq!(
        inventory_from_sources(&sources).unwrap(),
        [
            (
                "crates/example/src/lib.rs".to_string(),
                "tests::source_contract".to_string(),
            ),
            (
                "crates/other/src/lib.rs".to_string(),
                "constant_source_contract".to_string(),
            ),
            (
                "crates/other/src/lib.rs".to_string(),
                "direct_source_contract".to_string(),
            ),
        ]
    );
}

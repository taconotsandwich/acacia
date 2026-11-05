use super::*;
use crate::step_catalog::tests::{catalog_step, fixture_inventory, fixture_test};

#[test]
fn global_omissions_inventory_is_complete_and_deterministic() {
    let inventory = fixture_inventory(vec![
        fixture_test("covered", false),
        fixture_test("omitted_a", false),
        fixture_test("omitted_b", false),
    ]);
    let steps = [catalog_step(
        "fixture.step",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "fixture",
            "--test",
            "covered",
            "--features",
            "gated",
        ],
    )];
    let tests = crate::step_catalog::cargo_tests(&inventory, &steps).expect("a cargo test step");
    let covered = crate::step_catalog::guard::covered_targets(&inventory, &tests);
    assert_eq!(
        target_omissions(&inventory, &covered),
        vec![
            "fixture:test:omitted_a [required-features=gated]",
            "fixture:test:omitted_b [required-features=gated]",
        ]
    );
}

#[test]
fn deferred_target_ledger_requires_exact_sorted_rationalized_omissions() {
    let inventory = fixture_inventory(vec![fixture_test("omitted", false)]);
    let none = BTreeSet::new();
    let target = "fixture:test:omitted [required-features=gated]";
    let rationale = "Deferred until an exact-evidence step owns this target.";
    let valid = format!("{target}\t{rationale}\n");
    assert!(validate_deferred_target_ledger_text(&inventory, &none, &valid).is_empty());

    let missing = validate_deferred_target_ledger_text(&inventory, &none, "");
    assert!(missing[0].contains("unreviewed Cargo target omissions"));

    let stale = format!("{target}\t{rationale}\nfixture:test:stale\t{rationale}\n");
    let stale_errors = validate_deferred_target_ledger_text(&inventory, &none, &stale);
    assert!(
        stale_errors
            .iter()
            .any(|error| error.contains("no longer omitted"))
    );

    for invalid in [
        format!("{target}\n"),
        format!("{target}\t\n"),
        format!("{target}\t{rationale}\n{target}\t{rationale}\n"),
        format!("fixture:test:z\t{rationale}\n{target}\t{rationale}\n"),
        format!(" {target}\t{rationale}\n"),
    ] {
        let errors = validate_deferred_target_ledger_text(&inventory, &none, &invalid);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("deferred-target ledger"), "{errors:?}");
    }
}

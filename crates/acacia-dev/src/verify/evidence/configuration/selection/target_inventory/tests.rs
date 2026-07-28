use super::*;
use crate::verify::evidence::{LibtestSelection, LibtestSuite};

fn fixture_inventory(targets: Vec<InventoryTarget>) -> CargoInventory {
    CargoInventory {
        packages: BTreeMap::from([(
            "fixture".to_string(),
            InventoryPackage {
                features: BTreeMap::from([("gated".to_string(), Vec::new())]),
                targets,
            },
        )]),
    }
}

fn fixture_test(name: &str, custom: bool) -> InventoryTarget {
    InventoryTarget {
        name: name.to_string(),
        kind: if custom {
            InventoryKind::CustomHarness
        } else {
            InventoryKind::IntegrationTest
        },
        required_features: BTreeSet::from(["gated".to_string()]),
        tested_by_default: true,
        doctest: false,
    }
}

fn libtest_fixture_step(args: Vec<&'static str>, target: &'static str, package_wide: bool) -> Step {
    Step::command("fixture.step", "fixture", "cargo", args).with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false).with_package_wide(package_wide),
        vec![LibtestSuite::new(
            "fixture",
            CargoTestTarget::IntegrationTest(target),
            vec!["sentinel"],
            1,
        )],
    ))
}

#[test]
fn verifier_cargo_targets_match_workspace_metadata() {
    let root = crate::workspace_root().expect("workspace root");
    let inventory = CargoInventory::workspace(&root).expect("workspace Cargo target inventory");
    let steps = all_steps();
    let errors = validate_catalog(&inventory, &steps);
    assert!(
        errors.is_empty(),
        "verifier Cargo target inventory mismatches:\n{}",
        errors.join("\n")
    );
    let omissions = omissions::target_omissions(&inventory, &steps);
    assert!(
        omissions.windows(2).all(|pair| pair[0] < pair[1]),
        "global Cargo target omissions must be sorted and unique: {omissions:?}"
    );
    let deferral_errors = omissions::validate_deferred_target_ledger(&inventory, &steps);
    assert!(
        deferral_errors.is_empty(),
        "deferred Cargo target ledger mismatches:\n{}",
        deferral_errors.join("\n")
    );
}

#[test]
fn inventory_rejects_missing_required_features() {
    let inventory = fixture_inventory(vec![fixture_test("gated_test", false)]);
    let step = libtest_fixture_step(
        vec!["test", "-p", "fixture", "--test", "gated_test"],
        "gated_test",
        false,
    );
    let errors = validate_catalog(&inventory, &[step]);
    assert!(errors
        .iter()
        .any(|error| error.contains("requires features")));
}

#[test]
fn inventory_rejects_nonexistent_suite_targets() {
    let inventory = fixture_inventory(vec![fixture_test("real_test", false)]);
    let step = libtest_fixture_step(
        vec![
            "test",
            "-p",
            "fixture",
            "--test",
            "missing_test",
            "--features",
            "gated",
        ],
        "missing_test",
        false,
    );
    let errors = validate_catalog(&inventory, &[step]);
    assert!(errors
        .iter()
        .any(|error| error.contains("no target matching test:missing_test")));
}

#[test]
fn inventory_reports_every_omitted_package_wide_target() {
    let inventory = fixture_inventory(vec![
        fixture_test("claimed", false),
        fixture_test("omitted_a", false),
        fixture_test("omitted_b", false),
    ]);
    let step = libtest_fixture_step(
        vec!["test", "-p", "fixture", "--features", "gated"],
        "claimed",
        true,
    );
    let errors = validate_catalog(&inventory, &[step]);
    let coverage = errors
        .iter()
        .find(|error| error.contains("uncovered targets"))
        .expect("package-wide omission error");
    assert!(coverage.contains("omitted_a"));
    assert!(coverage.contains("omitted_b"));
}

#[test]
fn global_omissions_inventory_is_complete_and_deterministic() {
    let inventory = fixture_inventory(vec![
        fixture_test("covered", false),
        fixture_test("omitted_a", false),
        fixture_test("omitted_b", false),
    ]);
    let step = libtest_fixture_step(
        vec![
            "test",
            "-p",
            "fixture",
            "--test",
            "covered",
            "--features",
            "gated",
        ],
        "covered",
        false,
    );
    assert_eq!(
        omissions::target_omissions(&inventory, &[step]),
        vec![
            "fixture:test:omitted_a [required-features=gated]",
            "fixture:test:omitted_b [required-features=gated]",
        ]
    );
}

#[test]
fn deferred_target_ledger_requires_exact_sorted_rationalized_omissions() {
    let inventory = fixture_inventory(vec![fixture_test("omitted", false)]);
    let target = "fixture:test:omitted [required-features=gated]";
    let rationale = "Deferred until an exact-evidence step owns this target.";
    let valid = format!("{target}\t{rationale}\n");
    assert!(omissions::validate_deferred_target_ledger_text(&inventory, &[], &valid).is_empty());

    let missing = omissions::validate_deferred_target_ledger_text(&inventory, &[], "");
    assert!(missing[0].contains("unreviewed Cargo target omissions"));

    let stale = format!("{target}\t{rationale}\nfixture:test:stale\t{rationale}\n");
    let stale_errors = omissions::validate_deferred_target_ledger_text(&inventory, &[], &stale);
    assert!(stale_errors
        .iter()
        .any(|error| error.contains("no longer omitted")));

    for invalid in [
        format!("{target}\n"),
        format!("{target}\t\n"),
        format!("{target}\t{rationale}\n{target}\t{rationale}\n"),
        format!("fixture:test:z\t{rationale}\n{target}\t{rationale}\n"),
        format!(" {target}\t{rationale}\n"),
    ] {
        let errors = omissions::validate_deferred_target_ledger_text(&inventory, &[], &invalid);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("deferred-target ledger"), "{errors:?}");
    }
}

#[test]
fn inventory_rejects_custom_harness_mislabeled_as_libtest() {
    let inventory = fixture_inventory(vec![fixture_test("acceptance", true)]);
    let step = libtest_fixture_step(
        vec![
            "test",
            "-p",
            "fixture",
            "--test",
            "acceptance",
            "--features",
            "gated",
        ],
        "acceptance",
        false,
    );
    let errors = validate_catalog(&inventory, &[step]);
    assert!(errors.iter().any(|error| error.contains("custom harness")));
}

#[test]
fn cargo_selection_fails_closed_on_unparsed_options() {
    let error = command_selection(&[
        "test",
        "-p",
        "fixture",
        "--future-target-selector",
        "gated_test",
    ])
    .expect_err("unknown Cargo selector must fail closed");
    assert!(error.contains("unparsed Cargo option"));
}

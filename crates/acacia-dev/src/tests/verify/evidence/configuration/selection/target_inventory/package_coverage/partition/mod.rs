use super::*;
use crate::verify::{
    CargoTestTarget, EvidencePolicy, InventoryPackage, LibtestSelection, LibtestSuite,
};

fn inventory(packages: &[&str]) -> CargoInventory {
    CargoInventory {
        packages: packages
            .iter()
            .map(|package| {
                (
                    (*package).to_owned(),
                    InventoryPackage {
                        features: std::collections::BTreeMap::new(),
                        dependency_features: std::collections::BTreeMap::new(),
                        dependency_available_features: std::collections::BTreeMap::new(),
                        targets: Vec::new(),
                    },
                )
            })
            .collect(),
    }
}

fn packages(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// A package-wide `cargo test` step for `package`, claiming the bin target the
/// fixtures below name: `acacia-editor-mcp` is bin-only, so a lib suite here
/// would claim a target its named step could never execute.
fn libtest_step(id: &'static str, package: &'static str) -> Step {
    Step::command(id, "fixture", "cargo", vec!["test", "-p", package]).with_evidence(
        EvidencePolicy::libtest(
            LibtestSelection::new(None, false, false).with_package_wide(true),
            vec![LibtestSuite::new(package, CargoTestTarget::Bin(package))],
        ),
    )
}

#[test]
fn breadth_packages_are_derived_from_live_packages_and_policy_exceptions() {
    let live = inventory(&["acacia-core", "acacia-dev", "acacia-pkg"]);
    let exclusions = &[(
        "acacia-pkg",
        "acacia-pkg is excluded from package coverage in this fixture.",
    )];
    let (breadth, named) = coverage_partition(&live, &["acacia-dev"], exclusions).unwrap();
    assert_eq!(breadth, packages(&["acacia-core"]));
    assert_eq!(named, packages(&["acacia-dev"]));

    let stale = coverage_partition(&inventory(&["acacia-core"]), &["acacia-dev"], &[]).unwrap_err();
    assert!(stale.contains("absent from live Cargo metadata"), "{stale}");
}

#[test]
fn overlapping_coverage_claims_fail_closed() {
    let named = packages(&["acacia-dev"]);
    let excluded = packages(&["acacia-dev"]);
    let error = validate_disjoint(&named, &excluded).unwrap_err();
    assert!(error.contains("named-step coverage list"), "{error}");
    assert!(error.contains("package exclusion ledger"), "{error}");
    assert!(error.contains("acacia-dev"), "{error}");
}

#[test]
fn named_step_coverage_requires_an_executing_cargo_test_step() {
    let named = packages(&["acacia-editor-mcp"]);
    let error = validate_named_step_execution(&named, &[]).unwrap_err();
    assert!(error.contains("acacia-editor-mcp"), "{error}");

    let breadth = libtest_step("breadth.acacia-editor-mcp", "acacia-editor-mcp");
    let error = validate_named_step_execution(&named, &[breadth]).unwrap_err();
    assert!(
        error.contains("no named non-breadth cargo test step executes"),
        "{error}"
    );

    let compile_only = Step::command(
        "fast.editor-mcp-check",
        "fixture",
        "cargo",
        vec!["test", "-p", "acacia-editor-mcp", "--no-run"],
    )
    .with_evidence(EvidencePolicy::CompileOnly);
    let error = validate_named_step_execution(&named, &[compile_only]).unwrap_err();
    assert!(error.contains("acacia-editor-mcp"), "{error}");

    let executing = libtest_step("fast.editor-mcp-tests", "acacia-editor-mcp");
    validate_named_step_execution(&named, &[executing]).unwrap();
}

#[test]
fn coverage_lists_require_sorted_canonical_rows_and_reasoned_exclusions() {
    let unsorted = validated_list(&["acacia-dev", "acacia-core"], "fixture list").unwrap_err();
    assert!(
        unsorted.contains("strictly sorted and unique"),
        "{unsorted}"
    );
    let noncanonical = validated_list(&["acacia_core"], "fixture list").unwrap_err();
    assert!(
        noncanonical.contains("noncanonical package"),
        "{noncanonical}"
    );

    let vague = validated_exclusions(&[("acacia-core", "no oracle yet")]).unwrap_err();
    assert!(vague.contains("subject-specific rationale"), "{vague}");
    let reasoned = validated_exclusions(&[(
        "acacia-core",
        "acacia-core is excluded from package coverage in this fixture.",
    )])
    .unwrap();
    assert_eq!(reasoned, packages(&["acacia-core"]));
}

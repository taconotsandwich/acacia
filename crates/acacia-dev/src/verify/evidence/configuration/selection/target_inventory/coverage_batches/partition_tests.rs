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
                        features: BTreeMap::new(),
                        dependency_features: BTreeMap::new(),
                        dependency_available_features: BTreeMap::new(),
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

fn libtest_step(id: &'static str, package: &'static str) -> Step {
    Step::command(id, "fixture", "cargo", vec!["test", "-p", package]).with_evidence(
        EvidencePolicy::libtest(
            LibtestSelection::new(None, false, false).with_package_wide(true),
            vec![LibtestSuite::new(
                package,
                CargoTestTarget::Lib,
                vec!["sentinel"],
                1,
            )],
        ),
    )
}

#[test]
fn every_workspace_package_is_claimed_exactly_once() {
    let batches = packages(&["acacia-core"]);
    let named = packages(&["acacia-dev"]);
    let excluded = packages(&["acacia-pkg"]);
    let live = inventory(&["acacia-core", "acacia-dev", "acacia-pkg"]);
    validate_workspace_partition(&live, &batches, &named, &excluded).unwrap();

    let joined = inventory(&["acacia-core", "acacia-dev", "acacia-pkg", "acacia-net"]);
    let error = validate_workspace_partition(&joined, &batches, &named, &excluded).unwrap_err();
    assert!(error.contains("unclaimed=[\"acacia-net\"]"), "{error}");

    let retired = inventory(&["acacia-core", "acacia-dev"]);
    let error = validate_workspace_partition(&retired, &batches, &named, &excluded).unwrap_err();
    assert!(error.contains("absent from live Cargo metadata"), "{error}");
}

#[test]
fn overlapping_coverage_claims_fail_closed() {
    let batches = packages(&["acacia-core", "acacia-dev"]);
    let named = packages(&["acacia-dev"]);
    let excluded = packages(&["acacia-core"]);
    let error = validate_disjoint(&batches, &named, &BTreeSet::new()).unwrap_err();
    assert!(error.contains("named-step coverage list"), "{error}");
    assert!(error.contains("acacia-dev"), "{error}");

    let error = validate_disjoint(&batches, &BTreeSet::new(), &excluded).unwrap_err();
    assert!(error.contains("package exclusion ledger"), "{error}");
    assert!(error.contains("acacia-core"), "{error}");

    validate_disjoint(&batches, &BTreeSet::new(), &BTreeSet::new()).unwrap();
}

#[test]
fn named_step_coverage_requires_an_executing_cargo_test_step() {
    let named = packages(&["acacia-editor-mcp"]);
    let error = validate_named_step_execution(&named, &[]).unwrap_err();
    assert!(error.contains("acacia-editor-mcp"), "{error}");

    let breadth = libtest_step("breadth.e9.acacia-editor-mcp", "acacia-editor-mcp");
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

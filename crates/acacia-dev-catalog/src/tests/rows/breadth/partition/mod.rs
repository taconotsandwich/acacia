use super::*;
use crate::cargo_inventory::InventoryPackage;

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

#[test]
fn breadth_packages_are_derived_from_live_packages_and_policy_exceptions() {
    let live = inventory(&["acacia-core", "acacia-dev-check", "acacia-pkg"]);
    let exclusions = &[(
        "acacia-pkg",
        "acacia-pkg is excluded from package coverage in this fixture.",
    )];
    let (breadth, named) = coverage_partition(&live, &["acacia-dev-check"], exclusions).unwrap();
    assert_eq!(breadth, packages(&["acacia-core"]));
    assert_eq!(named, packages(&["acacia-dev-check"]));

    let stale =
        coverage_partition(&inventory(&["acacia-core"]), &["acacia-dev-check"], &[]).unwrap_err();
    assert!(stale.contains("absent from live Cargo metadata"), "{stale}");
}

#[test]
fn overlapping_coverage_claims_fail_closed() {
    let named = packages(&["acacia-dev-check"]);
    let excluded = packages(&["acacia-dev-check"]);
    let error = validate_disjoint(&named, &excluded).unwrap_err();
    assert!(error.contains("named-step coverage list"), "{error}");
    assert!(error.contains("package exclusion ledger"), "{error}");
    assert!(error.contains("acacia-dev-check"), "{error}");
}

#[test]
fn coverage_lists_require_sorted_canonical_rows_and_reasoned_exclusions() {
    let unsorted =
        validated_list(&["acacia-dev-check", "acacia-core"], "fixture list").unwrap_err();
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

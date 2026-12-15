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

    let stale = coverage_partition(&inventory(&["acacia-core"]), &["acacia-dev-check"], &[]).unwrap_err();
    assert!(matches!(stale, RowsError::StaleCoverageClaims { .. }), "{stale}");
    assert!(stale.to_string().contains("absent from live Cargo metadata"), "{stale}");
}

#[test]
fn overlapping_coverage_claims_fail_closed() {
    let named = packages(&["acacia-dev-check"]);
    let excluded = packages(&["acacia-dev-check"]);
    let error = validate_disjoint(&named, &excluded).unwrap_err();
    assert!(matches!(error, RowsError::OverlappingCoverageClaims { .. }), "{error}");
    let message = error.to_string();
    assert!(message.contains("named-step coverage list"), "{error}");
    assert!(message.contains("package exclusion ledger"), "{error}");
    assert!(message.contains("acacia-dev-check"), "{error}");
}

#[test]
fn coverage_lists_require_sorted_canonical_rows_and_reasoned_exclusions() {
    let unsorted = validated_list(&["acacia-dev-check", "acacia-core"], "fixture list").unwrap_err();
    assert!(
        matches!(unsorted, RowsError::UnsortedOrDuplicatePackage { .. }),
        "{unsorted}"
    );
    let noncanonical = validated_list(&["acacia_core"], "fixture list").unwrap_err();
    assert!(
        matches!(noncanonical, RowsError::NoncanonicalPackage { .. }),
        "{noncanonical}"
    );

    let vague = validated_exclusions(&[("acacia-core", "no oracle yet")]).unwrap_err();
    assert!(
        matches!(vague, RowsError::InvalidExclusionRationale { .. }),
        "{vague}"
    );
    let reasoned = validated_exclusions(&[(
        "acacia-core",
        "acacia-core is excluded from package coverage in this fixture.",
    )])
    .unwrap();
    assert_eq!(reasoned, packages(&["acacia-core"]));
}

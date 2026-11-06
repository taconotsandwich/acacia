use super::*;

#[test]
fn interaction_delta_rejects_presentation_but_allows_server_owned_core() {
    let package_inventory = ResolvedFeatureInventory {
        packages: BTreeSet::from(["acacia-render2d".to_string()]),
        features: BTreeMap::from([(
            "acacia-render2d".to_string(),
            BTreeSet::from(["asset-data".to_string()]),
        )]),
    };
    let scripting_inventory = ResolvedFeatureInventory {
        packages: BTreeSet::from(["acacia-script-cs".to_string()]),
        features: BTreeMap::from([(
            "acacia-script-cs".to_string(),
            BTreeSet::from(["acacia-core".to_string()]),
        )]),
    };
    let combined_inventory = ResolvedFeatureInventory {
        packages: BTreeSet::from([
            "acacia-render".to_string(),
            "acacia-render2d".to_string(),
            "acacia-script-cs".to_string(),
        ]),
        features: BTreeMap::from([
            (
                "acacia-render2d".to_string(),
                BTreeSet::from(["asset-data".to_string(), "render".to_string()]),
            ),
            (
                "acacia-script-cs".to_string(),
                BTreeSet::from(["acacia-core".to_string(), "dimension-3d".to_string()]),
            ),
        ]),
    };
    let mut mismatches = BTreeSet::new();

    collect_managed_server_interaction_mismatches(
        "acacia-tilemap",
        &package_inventory,
        &scripting_inventory,
        &combined_inventory,
        &crate_ownership_map(),
        &mut mismatches,
    );

    assert_eq!(mismatches.len(), 2, "{mismatches:#?}");
    assert!(
        mismatches
            .iter()
            .any(|mismatch| { mismatch.contains("activates crate acacia-render ") })
    );
    assert!(
        mismatches
            .iter()
            .any(|mismatch| { mismatch.contains("enables acacia-render2d/render ") })
    );
    assert!(
        mismatches
            .iter()
            .all(|mismatch| !mismatch.contains("acacia-script-cs/dimension-3d")),
        "server-owned core dimension propagation is expected: {mismatches:#?}"
    );
}

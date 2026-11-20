use std::ffi::OsStr;

use super::*;
use crate::{
    cargo_inventory::{InventoryKind, InventoryPackage},
    test_support::fixture_target,
};

fn inventory() -> CargoInventory {
    CargoInventory {
        packages: [
            "acacia-core",
            "acacia-ecs",
            "acacia-fs",
            "acacia-render",
            "acacia-runtime",
        ]
        .into_iter()
        .map(|name| {
            (
                name.to_owned(),
                InventoryPackage {
                    features: BTreeMap::new(),
                    dependency_features: BTreeMap::new(),
                    dependency_available_features: BTreeMap::new(),
                    targets: vec![fixture_target(name, "lib", InventoryKind::Library)],
                },
            )
        })
        .collect(),
    }
}

#[test]
fn one_lane_keeps_the_original_resource_and_environment() {
    let inventory = inventory();
    let default = feature_coverage_rows(&inventory, None).unwrap();
    let explicit = feature_coverage_rows(&inventory, Some(OsStr::new("1"))).unwrap();
    assert!(!default.is_empty());
    assert_eq!(default, explicit);
    for row in default {
        assert_eq!(row.resources(), ["feature-coverage"]);
        assert!(row.env.is_empty(), "{}", row.id);
    }
}

#[test]
fn multiple_lanes_leave_rows_unassigned_in_the_step_json() {
    let inventory = inventory();
    for lanes in ["2", "4"] {
        let rows = feature_coverage_rows(&inventory, Some(OsStr::new(lanes))).unwrap();
        assert!(rows.iter().any(|row| row.id.ends_with(".pairs")));
        for row in &rows {
            assert!(row.env.is_empty(), "{}", row.id);
            assert!(row.resources().is_empty(), "{}", row.id);
            let line: serde_json::Value =
                serde_json::from_str(&json_line(Path::new("."), row).unwrap()).unwrap();
            assert_eq!(line["env"], serde_json::json!({}), "{}", row.id);
            assert_eq!(line["resource"], serde_json::json!([]), "{}", row.id);
        }
    }
}

#[test]
fn invalid_lane_counts_name_the_environment_variable() {
    for value in [
        "",
        "0",
        "01",
        "-1",
        "+4",
        "four",
        " 4",
        "1.5",
        "999999999999999999999999999999999999",
    ] {
        let error =
            feature_coverage_rows(&CargoInventory::default(), Some(OsStr::new(value))).unwrap_err();
        assert!(
            error.contains("ACACIA_CHECK_JOBS must be a positive integer"),
            "{value:?}: {error}"
        );
    }
}

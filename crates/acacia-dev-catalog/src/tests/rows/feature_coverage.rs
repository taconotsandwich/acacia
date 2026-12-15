use std::ffi::OsStr;

use super::*;
use crate::{
    cargo_inventory::{InventoryKind, InventoryPackage},
    test_support::fixture_target,
};

fn package(name: &str) -> InventoryPackage {
    InventoryPackage {
        features: BTreeMap::new(),
        dependency_features: BTreeMap::new(),
        dependency_available_features: BTreeMap::new(),
        targets: vec![fixture_target(name, "lib", InventoryKind::Library)],
    }
}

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
        .map(|name| (name.to_owned(), package(name)))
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
        assert!(rows.iter().any(|row| row.id.contains(".pairs")));
        for row in &rows {
            assert!(row.env.is_empty(), "{}", row.id);
            assert!(row.resources().is_empty(), "{}", row.id);
            let line: serde_json::Value = serde_json::from_str(&json_line(Path::new("."), row).unwrap()).unwrap();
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
        let error = feature_coverage_rows(&CargoInventory::default(), Some(OsStr::new(value))).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("ACACIA_CHECK_JOBS must be a positive integer"),
            "{value:?}: {error}"
        );
    }
}

#[test]
fn transitive_workspace_dependencies_sort_before_direct_dependencies() {
    let mut inventory = inventory();
    inventory.packages.retain(|name, _| {
        matches!(
            name.as_str(),
            "acacia-core" | "acacia-fs" | "acacia-render" | "acacia-runtime"
        )
    });
    inventory.packages.get_mut("acacia-core").unwrap().dependency_features =
        [("acacia-render".to_owned(), false)].into();
    inventory.packages.get_mut("acacia-fs").unwrap().dependency_features =
        [("acacia-runtime".to_owned(), false)].into();
    inventory
        .packages
        .get_mut("acacia-runtime")
        .unwrap()
        .dependency_features = [("acacia-render".to_owned(), false)].into();
    let rows = feature_coverage_rows(&inventory, None).unwrap();
    let first = |package| {
        rows.iter()
            .position(|row| row.id.starts_with(&format!("feature-coverage.{package}.")))
            .unwrap()
    };
    assert!(first("acacia-fs") < first("acacia-core"));
}

#[test]
fn depth_two_rows_sort_by_their_partition_cost() {
    let mut inventory = inventory();
    inventory.packages.retain(|name, _| name == "acacia-ecs");
    inventory.packages.get_mut("acacia-ecs").unwrap().features = [
        "default",
        "std",
        "parallel",
        "dimension-2d",
        "dimension-3d",
        "authoring",
    ]
    .into_iter()
    .map(|feature| (feature.to_owned(), Vec::new()))
    .collect();
    let rows = feature_coverage_rows(&inventory, None).unwrap();
    assert_eq!(
        rows.into_iter().map(|row| row.id).collect::<Vec<_>>(),
        [
            "feature-coverage.acacia-ecs.x86_64-pc-windows-gnu.pairs",
            "feature-coverage.acacia-ecs.x86_64-unknown-linux-gnu.each",
            "feature-coverage.acacia-ecs.x86_64-unknown-linux-gnu.pairs.part-1-of-2",
            "feature-coverage.acacia-ecs.x86_64-unknown-linux-gnu.pairs.part-2-of-2",
            "feature-coverage.acacia-ecs.aarch64-apple-darwin.each",
            "feature-coverage.acacia-ecs.aarch64-apple-darwin.pairs.part-1-of-2",
            "feature-coverage.acacia-ecs.aarch64-apple-darwin.pairs.part-2-of-2",
            "feature-coverage.acacia-ecs.x86_64-pc-windows-gnu.each",
            "feature-coverage.acacia-ecs.aarch64-unknown-none.pairs",
            "feature-coverage.acacia-ecs.aarch64-unknown-none.each",
        ]
    );
}

#[test]
fn large_feature_rows_split_their_commands_ids_and_costs() {
    let mut inventory = inventory();
    for name in [
        "acacia-asset",
        "acacia-binary",
        "acacia-collections",
        "acacia-console",
        "acacia-editor-host",
    ] {
        inventory.packages.insert(name.to_owned(), package(name));
    }
    inventory.packages.get_mut("acacia-editor-host").unwrap().features =
        (0..13).map(|index| (format!("feature-{index}"), Vec::new())).collect();
    for (package, dependency) in [
        ("acacia-fs", "acacia-core"),
        ("acacia-core", "acacia-ecs"),
        ("acacia-ecs", "acacia-render"),
        ("acacia-render", "acacia-runtime"),
        ("acacia-runtime", "acacia-asset"),
        ("acacia-asset", "acacia-binary"),
        ("acacia-binary", "acacia-collections"),
        ("acacia-collections", "acacia-console"),
    ] {
        inventory.packages.get_mut(package).unwrap().dependency_features = [(dependency.to_owned(), false)].into();
    }

    let one_lane = feature_coverage_rows(&inventory, Some(OsStr::new("1"))).unwrap();
    let four_lanes = feature_coverage_rows(&inventory, Some(OsStr::new("4"))).unwrap();
    assert_eq!(
        one_lane.iter().map(|row| row.id).collect::<Vec<_>>(),
        four_lanes.iter().map(|row| row.id).collect::<Vec<_>>(),
    );

    let prefix = "feature-coverage.acacia-editor-host.aarch64-apple-darwin.each";
    let parts = one_lane
        .iter()
        .filter(|row| row.id.starts_with(prefix))
        .collect::<Vec<_>>();
    assert_eq!(
        parts.iter().map(|row| row.id).collect::<Vec<_>>(),
        [
            "feature-coverage.acacia-editor-host.aarch64-apple-darwin.each.part-1-of-2",
            "feature-coverage.acacia-editor-host.aarch64-apple-darwin.each.part-2-of-2",
        ]
    );
    for (part, row) in parts.iter().enumerate() {
        let number = part + 1;
        assert_eq!(
            row.name,
            format!("acacia-editor-host aarch64-apple-darwin each feature coverage (part {number} of 2)")
        );
        assert_eq!(row.args[row.args.len() - 2], "--partition", "{}", row.id);
        assert_eq!(row.args[row.args.len() - 1], format!("{number}/2"), "{}", row.id);
    }

    let fs = one_lane
        .iter()
        .position(|row| row.id == "feature-coverage.acacia-fs.aarch64-apple-darwin.each")
        .unwrap();
    let host = one_lane.iter().position(|row| row.id == parts[0].id).unwrap();
    // The dependency chain gives acacia-fs cost 9. Each host part has 8 runs.
    assert!(fs < host);
}

#[test]
fn rows_with_twelve_or_fewer_feature_sets_keep_their_identity() {
    let mut inventory = CargoInventory::default();
    inventory
        .packages
        .insert("acacia-editor-host".to_owned(), package("acacia-editor-host"));
    inventory.packages.get_mut("acacia-editor-host").unwrap().features =
        (0..10).map(|index| (format!("feature-{index}"), Vec::new())).collect();
    let package = inventory.packages.get_mut("acacia-editor-host").unwrap();
    // Cargo metadata represents this optional dependency as a feature even
    // though cargo-hack does not schedule it.
    package
        .features
        .insert("implicit-optional".to_owned(), vec!["dep:implicit-optional".to_owned()]);
    package.dependency_features = [("implicit-optional".to_owned(), true)].into();

    let rows = feature_coverage_rows(&inventory, None).unwrap();
    let row = rows
        .iter()
        .find(|row| row.id == "feature-coverage.acacia-editor-host.aarch64-apple-darwin.each")
        .unwrap();
    assert_eq!(
        row.name,
        "acacia-editor-host aarch64-apple-darwin each feature coverage"
    );
    assert!(!row.args.contains(&"--partition"));
}

#[test]
fn equal_costs_preserve_the_original_package_target_and_mode_order() {
    let mut inventory = inventory();
    inventory
        .packages
        .retain(|name, _| matches!(name.as_str(), "acacia-core" | "acacia-fs"));
    let original = inventory
        .packages
        .iter()
        .flat_map(|(name, package)| {
            package_checks(&Package {
                name,
                features: &package.features,
                library: true,
            })
            .unwrap()
            .into_iter()
            .map(move |check| feature_row(name, check, 1).id)
        })
        .collect::<Vec<_>>();
    let sorted = feature_coverage_rows(&inventory, None)
        .unwrap()
        .into_iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    assert_eq!(sorted, original);
}

#[test]
fn excluded_packages_produce_no_feature_coverage_rows() {
    let mut inventory = CargoInventory::default();
    inventory
        .packages
        .insert("acacia-core".to_owned(), package("acacia-core"));
    for (excluded, _) in EXCLUDED_PACKAGES {
        inventory.packages.insert((*excluded).to_owned(), package(excluded));
    }
    let rows = feature_coverage_rows(&inventory, None).unwrap();
    assert!(!rows.is_empty());
    for (excluded, _) in EXCLUDED_PACKAGES {
        let prefix = format!("feature-coverage.{excluded}.");
        assert!(
            rows.iter().all(|row| !row.id.starts_with(&prefix)),
            "excluded package `{excluded}` produced a feature-coverage row"
        );
    }
}

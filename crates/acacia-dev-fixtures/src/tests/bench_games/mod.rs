use std::collections::BTreeSet;

use acacia_project::manifest::ProjectManifest;

use super::*;
use crate::bench_project::{copy_clean_project_tree, workspace_root};

#[test]
fn the_objects_are_separate_nodes_around_the_middle_of_the_view() {
    for (objects, transform) in [(Objects::Sprites, "transform_2d"), (Objects::Meshes, "transform_3d")] {
        let world: toml::Table =
            toml::from_str(&objects.nodes("[node.components.Marker]\nValue = 1\n")).expect("a world's text");
        let nodes = world["node"].as_array().expect("the world's nodes");
        let mut ids = BTreeSet::new();
        let mut places = BTreeSet::new();
        let mut sum = [0.0, 0.0];
        for node in nodes {
            assert_eq!(node["components"]["Marker"]["Value"].as_integer(), Some(1));
            ids.insert(node["id"].as_str().expect("the node's id"));
            let position = &node[transform]["position"];
            places.insert(position.to_string());
            for (axis, sum) in sum.iter_mut().enumerate() {
                *sum += position[axis].as_float().expect("a coordinate");
            }
        }
        assert_eq!((nodes.len(), ids.len(), places.len()), (1000, 1000, 1000));
        assert!(sum.iter().all(|sum| sum.abs() < 1e-3), "the grid leans by {sum:?}");
    }
}

#[test]
fn configure_project_manifest_writes_mobile_packages_and_launch_values() {
    let root = workspace_root().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path().join("sample-3d-minimal");
    copy_clean_project_tree(&root.join("samples/sample-3d-minimal"), &project).unwrap();

    let game = Game {
        sample: "sample-3d-minimal",
        objects: Some(Objects::Meshes),
    };
    configure_project_manifest(
        &project,
        &game,
        &["acacia-window", "acacia-platform-build", "acacia-platform-android"],
        &[("bench.frametiming.warmup", "60"), ("bench.frametiming.samples", "120")],
    )
    .unwrap();

    let manifest = ProjectManifest::load(&project).expect("rewritten manifest stays valid");
    for package in [
        "acacia-window",
        "acacia-platform-build",
        "acacia-platform-android",
        "acacia-import-obj",
    ] {
        assert!(
            manifest.engine.packages.enabled.iter().any(|item| item == package),
            "missing package {package} in {:?}",
            manifest.engine.packages.enabled
        );
    }
    assert_eq!(
        manifest.launch.get("bench.frametiming.warmup").map(String::as_str),
        Some("60")
    );
    assert_eq!(
        manifest.launch.get("bench.frametiming.samples").map(String::as_str),
        Some("120")
    );
}

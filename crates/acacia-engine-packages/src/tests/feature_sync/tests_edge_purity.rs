use super::contracts::{
    GraphEdge, GraphNode, edge_feature_purity_mismatches, first_party_edges, is_tooling_feature,
};

fn leaf(name: &str) -> GraphNode {
    GraphNode {
        name: name.to_string(),
        edges: Vec::new(),
    }
}

fn edge(target: &str, features: &[&str]) -> GraphEdge {
    GraphEdge {
        target: target.to_string(),
        name: target.to_string(),
        optional: false,
        features: features.iter().map(|feature| feature.to_string()).collect(),
    }
}

fn optional_edge(target: &str, features: &[&str]) -> GraphEdge {
    GraphEdge {
        optional: true,
        ..edge(target, features)
    }
}

#[test]
fn edge_purity_flags_authoring_feature_on_in_closure_edge() {
    // The exact leak this contract exists to catch: a game-linkable root
    // enabling `authoring` on a first-party dependency edge.
    let graph = BTreeMap::from([
        (
            "acacia-runtime".to_string(),
            GraphNode {
                name: "acacia-runtime".to_string(),
                edges: vec![edge("acacia-node", &["authoring"])],
            },
        ),
        ("acacia-node".to_string(), leaf("acacia-node")),
    ]);

    let mismatches = edge_feature_purity_mismatches(&graph, &["acacia-runtime"]);
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert!(mismatches[0].contains("acacia-runtime"), "{mismatches:?}");
    assert!(mismatches[0].contains("acacia-node"), "{mismatches:?}");
    assert!(mismatches[0].contains("authoring"), "{mismatches:?}");
}

#[test]
fn edge_purity_ignores_authoring_feature_outside_closure() {
    // A tooling crate no game-linkable root reaches may enable `authoring`
    // freely; it is never linked into a game, so the same feature that is a
    // violation inside the closure is silent outside it.
    let graph = BTreeMap::from([
        (
            "acacia-runtime".to_string(),
            GraphNode {
                name: "acacia-runtime".to_string(),
                edges: vec![edge("acacia-core", &[])],
            },
        ),
        ("acacia-core".to_string(), leaf("acacia-core")),
        (
            "acacia-build".to_string(),
            GraphNode {
                name: "acacia-build".to_string(),
                edges: vec![edge("acacia-node", &["authoring"])],
            },
        ),
        ("acacia-node".to_string(), leaf("acacia-node")),
    ]);

    let mismatches = edge_feature_purity_mismatches(&graph, &["acacia-runtime"]);
    assert!(mismatches.is_empty(), "{mismatches:?}");
}

#[test]
fn edge_purity_flags_authoring_suffix_and_editor_prefix_features() {
    assert!(is_tooling_feature("authoring"));
    assert!(is_tooling_feature("shader-authoring"));
    assert!(is_tooling_feature("terrain-authoring"));
    assert!(is_tooling_feature("editor"));
    assert!(is_tooling_feature("editor-runtime"));
    // Capability features stay legal — the real feature-carrying edges the
    // game graph relies on must not trip either predicate.
    for capability in ["render3d", "lz4", "zstd", "asset-data", "world", "ffi-quic"] {
        assert!(!is_tooling_feature(capability), "{capability}");
    }

    // Both predicates fire through the full walk: a `-authoring` suffix and an
    // `editor` prefix on two edges of an in-closure crate.
    let graph = BTreeMap::from([
        (
            "acacia".to_string(),
            GraphNode {
                name: "acacia".to_string(),
                edges: vec![
                    edge("acacia-shader", &["shader-authoring"]),
                    edge("acacia-app", &["editor-overlay"]),
                ],
            },
        ),
        ("acacia-shader".to_string(), leaf("acacia-shader")),
        ("acacia-app".to_string(), leaf("acacia-app")),
    ]);

    let mismatches = edge_feature_purity_mismatches(&graph, &["acacia"]);
    assert_eq!(mismatches.len(), 2, "{mismatches:?}");
    assert!(
        mismatches.iter().any(|m| m.contains("shader-authoring")),
        "{mismatches:?}"
    );
    assert!(
        mismatches.iter().any(|m| m.contains("editor-overlay")),
        "{mismatches:?}"
    );
}

#[test]
fn edge_purity_checks_optional_in_closure_edges() {
    // Optional dependencies are not exempt from the payload check: an optional
    // edge can still be switched on by a package selection and would then unify
    // its features into the game. Build the edge through the real projection
    // from an optional dependency to prove it survives, then check it.
    let dependencies = BTreeMap::from([(
        "acacia-node".to_string(),
        CargoDependencyInfo {
            optional: true,
            default_features: false,
            path: Some(workspace_root().join("crates/acacia-vfx/../acacia-node/Cargo.toml")),
            features: vec!["authoring".to_string()],
        },
    )]);
    let crates = workspace_root().join("crates").canonicalize().unwrap();
    let edges = first_party_edges(&crates, &dependencies).unwrap();
    assert_eq!(
        edges.len(),
        1,
        "an optional path dependency must still yield an edge"
    );
    assert_eq!(edges[0].target, "acacia-node");
    assert!(edges[0].optional);
    assert_eq!(edges[0].features, vec!["authoring".to_string()]);

    let graph = BTreeMap::from([
        (
            "acacia-vfx".to_string(),
            GraphNode {
                name: "acacia-vfx".to_string(),
                edges,
            },
        ),
        ("acacia-node".to_string(), leaf("acacia-node")),
    ]);

    let mismatches = edge_feature_purity_mismatches(&graph, &["acacia-vfx"]);
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert!(mismatches[0].contains("acacia-vfx"), "{mismatches:?}");
    assert!(mismatches[0].contains("acacia-node"), "{mismatches:?}");
    assert!(mismatches[0].contains("authoring"), "{mismatches:?}");
}

#[test]
fn edge_purity_excludes_vendored_paths_but_checks_renamed_workspace_edges() {
    let root = std::env::temp_dir().join(format!("acacia-edge-purity-{}", std::process::id()));
    for directory in [
        "crates/acacia",
        "crates/acacia-runtime",
        "crates/acacia-node",
        "vendor/acacia-node",
    ] {
        std::fs::create_dir_all(root.join(directory)).unwrap();
    }
    std::fs::write(root.join("Cargo.toml"), "[workspace]\nresolver = \"3\"\n").unwrap();
    std::fs::write(
        root.join("crates/acacia/Cargo.toml"),
        "[package]\nname = \"acacia\"\n\
         [dependencies]\n\
         codec = { path = \"../../vendor/acacia-node\", features = [\"editor\"] }\n\
         node-alias = { path = \"../acacia-node\", optional = true, features = [\"authoring\"] }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/acacia-runtime/Cargo.toml"),
        "[package]\nname = \"acacia-runtime\"\n",
    )
    .unwrap();
    for directory in ["crates/acacia-node", "vendor/acacia-node"] {
        std::fs::write(
            root.join(directory).join("Cargo.toml"),
            "[package]\nname = \"acacia-node\"\n",
        )
        .unwrap();
    }

    let report = edge_feature_purity_contract_report(&root);
    std::fs::remove_dir_all(root).unwrap();
    let mismatches = report.unwrap().mismatches;
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert!(mismatches[0].contains("node-alias"), "{mismatches:?}");
    assert!(mismatches[0].contains("authoring"), "{mismatches:?}");
}

#[test]
fn edge_purity_does_not_follow_unactivated_transitive_optional_edges() {
    // A root's optional dependency is a selectable package entry point. Its
    // normal child remains game-linkable, while its dormant optional helper
    // and that helper's tooling edge do not enter the active closure.
    let graph = BTreeMap::from([
        (
            "acacia".to_string(),
            GraphNode {
                name: "acacia".to_string(),
                edges: vec![optional_edge("acacia-selected", &[])],
            },
        ),
        (
            "acacia-selected".to_string(),
            GraphNode {
                name: "acacia-selected".to_string(),
                edges: vec![
                    edge("acacia-runtime-child", &[]),
                    optional_edge("acacia-dormant-helper", &[]),
                ],
            },
        ),
        (
            "acacia-runtime-child".to_string(),
            GraphNode {
                name: "acacia-runtime-child".to_string(),
                edges: vec![edge("acacia-node", &["authoring"])],
            },
        ),
        (
            "acacia-dormant-helper".to_string(),
            GraphNode {
                name: "acacia-dormant-helper".to_string(),
                edges: vec![edge("acacia-binary", &["authoring"])],
            },
        ),
        ("acacia-node".to_string(), leaf("acacia-node")),
        ("acacia-binary".to_string(), leaf("acacia-binary")),
    ]);

    let mismatches = edge_feature_purity_mismatches(&graph, &["acacia"]);
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert!(
        mismatches[0].contains("acacia-runtime-child"),
        "a normal child of a directly selected package must remain in closure: {mismatches:?}"
    );
    assert!(mismatches[0].contains("acacia-node"), "{mismatches:?}");
    assert!(
        mismatches
            .iter()
            .all(|mismatch| !mismatch.contains("acacia-dormant-helper")
                && !mismatch.contains("acacia-binary")),
        "an unactivated transitive optional dependency entered the closure: {mismatches:?}"
    );
}

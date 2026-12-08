use std::path::Path;

use serde_json::{Value, json};

use super::CargoMetadata;

const CRATES_ROOT: &str = "/repository/crates";

#[test]
fn features_requested_only_along_a_build_dependency_are_not_runtime_features() {
    facade_graph(&[], &[])
        .require_feature_and_package_purity(Path::new(CRATES_ROOT))
        .unwrap();
}

#[test]
fn a_normal_edge_authoring_feature_is_reported_and_the_video_data_is_not() {
    let error = facade_graph(&[], &["authoring"])
        .require_feature_and_package_purity(Path::new(CRATES_ROOT))
        .unwrap_err();

    assert_eq!(
        error,
        r#"normal dependency closure activated forbidden lanes: ["acacia-binary/authoring"]"#
    );
}

#[test]
fn a_weak_feature_applies_only_once_its_optional_dependency_is_enabled() {
    facade_graph(&["binary-tools"], &[])
        .require_feature_and_package_purity(Path::new(CRATES_ROOT))
        .unwrap();

    let error = facade_graph(&["binary", "binary-tools"], &[])
        .require_feature_and_package_purity(Path::new(CRATES_ROOT))
        .unwrap_err();
    assert!(error.contains(r#"["acacia-binary/authoring"]"#), "{error}");
}

#[test]
fn a_first_party_package_reached_through_a_third_party_keeps_its_unified_features() {
    let metadata = metadata(
        vec![
            package(
                "probe",
                "acacia-rust-facade-probe",
                "/probe",
                vec![dependency("acacia", None, false, &[], false)],
                json!({}),
            ),
            package(
                "facade",
                "acacia",
                &format!("{CRATES_ROOT}/acacia"),
                vec![dependency("thirdparty", None, false, &[], true)],
                json!({}),
            ),
            package(
                "thirdparty",
                "thirdparty",
                "/registry/thirdparty",
                vec![dependency("acacia-leaf", None, false, &["authoring"], true)],
                json!({}),
            ),
            package(
                "leaf",
                "acacia-leaf",
                &format!("{CRATES_ROOT}/acacia-leaf"),
                vec![],
                json!({ "authoring": [] }),
            ),
        ],
        vec![
            resolved("probe", &[("facade", None)], &[]),
            resolved("facade", &[("thirdparty", None)], &[]),
            resolved("thirdparty", &[("leaf", None)], &[]),
            resolved("leaf", &[], &["authoring"]),
        ],
    );

    let error = metadata
        .require_feature_and_package_purity(Path::new(CRATES_ROOT))
        .unwrap_err();
    assert!(error.contains(r#"["acacia-leaf/authoring"]"#), "{error}");
}

#[test]
fn unactivated_weak_optional_dependency_in_resolve_graph_is_excluded_from_normal_closure() {
    let metadata = metadata(
        vec![
            package(
                "probe",
                "acacia-rust-facade-probe",
                "/probe",
                vec![dependency("acacia", None, false, &["rendering3d"], false)],
                json!({}),
            ),
            package(
                "facade",
                "acacia",
                &format!("{CRATES_ROOT}/acacia"),
                vec![dependency("acacia-ui", None, true, &[], true)],
                json!({
                    "rendering3d": ["acacia-ui?/dimension-3d"],
                    "ui": ["dep:acacia-ui"],
                }),
            ),
            package(
                "ui",
                "acacia-ui",
                &format!("{CRATES_ROOT}/acacia-ui"),
                vec![dependency("acacia-ui-input", None, false, &[], true)],
                json!({ "default": [], "dimension-3d": [] }),
            ),
            package(
                "ui-input",
                "acacia-ui-input",
                &format!("{CRATES_ROOT}/acacia-ui-input"),
                vec![
                    dependency("acacia-ui-core", None, false, &[], true),
                    dependency("acacia-ui-compiler", Some("build"), false, &["authoring"], true),
                ],
                json!({ "default": [] }),
            ),
            package(
                "ui-compiler",
                "acacia-ui-compiler",
                &format!("{CRATES_ROOT}/acacia-ui-compiler"),
                vec![dependency("acacia-ui-core", None, false, &["authoring"], true)],
                json!({ "authoring": [] }),
            ),
            package(
                "ui-core",
                "acacia-ui-core",
                &format!("{CRATES_ROOT}/acacia-ui-core"),
                vec![],
                json!({ "authoring": [], "default": [] }),
            ),
        ],
        vec![
            resolved("probe", &[("facade", None)], &[]),
            resolved("facade", &[("ui", None)], &["rendering3d"]),
            resolved("ui", &[("ui-input", None)], &["default", "dimension-3d"]),
            resolved(
                "ui-input",
                &[("ui-core", None), ("ui-compiler", Some("build"))],
                &["default"],
            ),
            resolved("ui-compiler", &[("ui-core", None)], &["authoring"]),
            resolved("ui-core", &[], &["authoring", "default"]),
        ],
    );

    metadata
        .require_feature_and_package_purity(Path::new(CRATES_ROOT))
        .unwrap();
}

#[test]
fn activated_optional_normal_dependency_is_included_in_normal_closure() {
    let activated = metadata(
        vec![
            package(
                "probe",
                "acacia-rust-facade-probe",
                "/probe",
                vec![dependency("acacia", None, false, &["leaf"], false)],
                json!({}),
            ),
            package(
                "facade",
                "acacia",
                &format!("{CRATES_ROOT}/acacia"),
                vec![dependency("acacia-leaf", None, true, &["authoring"], true)],
                json!({ "leaf": ["dep:acacia-leaf"] }),
            ),
            package(
                "leaf",
                "acacia-leaf",
                &format!("{CRATES_ROOT}/acacia-leaf"),
                vec![],
                json!({ "authoring": [] }),
            ),
        ],
        vec![
            resolved("probe", &[("facade", None)], &[]),
            resolved("facade", &[("leaf", None)], &["leaf"]),
            resolved("leaf", &[], &["authoring"]),
        ],
    );
    let error = activated
        .require_feature_and_package_purity(Path::new(CRATES_ROOT))
        .unwrap_err();
    assert!(error.contains(r#"["acacia-leaf/authoring"]"#), "{error}");
}

/// The facade reaches acacia-binary through graph-view-ui's normal edge, and
/// through graph-view-ui's build-dependency acacia-ui-compiler, which asks for
/// `authoring`; so the unified metadata always lists `acacia-binary/authoring`.
/// The facade also has an optional acacia-binary edge and a weak feature on it.
fn facade_graph(probe_features: &[&str], graph_view_binary_features: &[&str]) -> CargoMetadata {
    let mut facade_edges = vec![("graph-view-ui", None), ("video", None)];
    if probe_features.contains(&"binary") {
        facade_edges.push(("binary", None));
    }
    metadata(
        vec![
            package(
                "probe",
                "acacia-rust-facade-probe",
                "/probe",
                vec![dependency("acacia", None, false, probe_features, false)],
                json!({}),
            ),
            package(
                "facade",
                "acacia",
                &format!("{CRATES_ROOT}/acacia"),
                vec![
                    dependency("acacia-graph-view-ui", None, false, &[], true),
                    dependency("acacia-binary", None, true, &[], true),
                    dependency("acacia-video", None, false, &["ui"], true),
                ],
                json!({
                    "binary": ["dep:acacia-binary"],
                    "binary-tools": ["acacia-binary?/authoring"],
                }),
            ),
            package(
                "graph-view-ui",
                "acacia-graph-view-ui",
                &format!("{CRATES_ROOT}/acacia-graph-view-ui"),
                vec![
                    dependency("acacia-binary", None, false, graph_view_binary_features, true),
                    dependency("acacia-ui-compiler", Some("build"), false, &[], true),
                ],
                json!({}),
            ),
            package(
                "ui-compiler",
                "acacia-ui-compiler",
                &format!("{CRATES_ROOT}/acacia-ui-compiler"),
                vec![dependency("acacia-binary", None, false, &["authoring"], true)],
                json!({}),
            ),
            package(
                "binary",
                "acacia-binary",
                &format!("{CRATES_ROOT}/acacia-binary"),
                vec![],
                json!({ "authoring": [], "default": [] }),
            ),
            package(
                "video",
                "acacia-video",
                &format!("{CRATES_ROOT}/acacia-video"),
                vec![],
                json!({ "authoring": [], "ui": ["authoring"] }),
            ),
        ],
        vec![
            resolved("probe", &[("facade", None)], &[]),
            resolved("facade", &facade_edges, probe_features),
            resolved(
                "graph-view-ui",
                &[("binary", None), ("ui-compiler", Some("build"))],
                &[],
            ),
            resolved("ui-compiler", &[("binary", None)], &[]),
            resolved("binary", &[], &["authoring", "default"]),
            resolved("video", &[], &["authoring", "ui"]),
        ],
    )
}

fn metadata(packages: Vec<Value>, nodes: Vec<Value>) -> CargoMetadata {
    CargoMetadata::parse(
        serde_json::to_vec(&json!({
            "packages": packages,
            "resolve": { "root": "probe", "nodes": nodes },
        }))
        .unwrap()
        .as_slice(),
    )
    .unwrap()
}

fn package(id: &str, name: &str, directory: &str, dependencies: Vec<Value>, features: Value) -> Value {
    json!({
        "id": id,
        "name": name,
        "manifest_path": format!("{directory}/Cargo.toml"),
        "dependencies": dependencies,
        "features": features,
        "targets": [],
    })
}

fn dependency(name: &str, kind: Option<&str>, optional: bool, features: &[&str], uses_default_features: bool) -> Value {
    json!({
        "name": name,
        "kind": kind,
        "optional": optional,
        "rename": null,
        "features": features,
        "uses_default_features": uses_default_features,
    })
}

fn resolved(id: &str, dependencies: &[(&str, Option<&str>)], features: &[&str]) -> Value {
    let dependencies = dependencies
        .iter()
        .map(|(package, kind)| json!({ "pkg": package, "dep_kinds": [{ "kind": kind }] }))
        .collect::<Vec<_>>();
    json!({ "id": id, "deps": dependencies, "features": features })
}

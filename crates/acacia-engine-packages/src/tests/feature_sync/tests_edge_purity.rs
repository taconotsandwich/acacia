use super::contracts::{edge_feature_purity_mismatches, is_tooling_feature};
use crate::cargo_workspace::CargoWorkspace;

/// The purity report for a game built from `roots` of a workspace of
/// `members`, each a folder under `crates/` with the rest of its manifest.
fn purity(roots: &[&str], members: &[(&str, &str)]) -> Vec<String> {
    let workspace = CargoWorkspace::fixture("", members).unwrap();
    edge_feature_purity_mismatches(&workspace, roots).unwrap()
}

const AUTHORING: &str = "[features]\nauthoring = []\n";

#[test]
fn edge_purity_flags_authoring_feature_on_in_closure_edge() {
    // The exact leak this contract exists to catch: a game-linkable root
    // enabling `authoring` on a first-party dependency edge.
    let mismatches = purity(
        &["acacia-runtime"],
        &[
            (
                "acacia-runtime",
                r#"
[dependencies]
acacia-node = { path = "../acacia-node", features = ["authoring"] }
"#,
            ),
            ("acacia-node", AUTHORING),
        ],
    );
    assert_eq!(
        mismatches,
        [
            "game-linkable crate acacia-runtime enables tooling feature authoring on first-party dependency acacia-node"
        ]
    );
}

#[test]
fn edge_purity_ignores_authoring_feature_outside_closure() {
    // A tooling crate no game-linkable root reaches may enable `authoring`
    // freely; it is never linked into a game, so the same feature that is a
    // violation inside the closure is silent outside it.
    let mismatches = purity(
        &["acacia-runtime"],
        &[
            (
                "acacia-runtime",
                "[dependencies]\nacacia-core = { path = \"../acacia-core\" }\n",
            ),
            ("acacia-core", ""),
            (
                "acacia-build",
                r#"
[dependencies]
acacia-node = { path = "../acacia-node", features = ["authoring"] }
"#,
            ),
            ("acacia-node", AUTHORING),
        ],
    );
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
    for capability in ["render3d", "lz4", "zstd", "asset-data", "world", "quic"] {
        assert!(!is_tooling_feature(capability), "{capability}");
    }

    // Both predicates fire through the full check: a `-authoring` suffix and
    // an `editor` prefix on two edges of an in-closure crate.
    let mismatches = purity(
        &["acacia"],
        &[
            (
                "acacia",
                r#"
[dependencies]
acacia-shader = { path = "../acacia-shader", features = ["shader-authoring"] }
acacia-app = { path = "../acacia-app", features = ["editor-overlay"] }
"#,
            ),
            ("acacia-shader", "[features]\nshader-authoring = []\n"),
            ("acacia-app", "[features]\neditor-overlay = []\n"),
        ],
    );
    assert_eq!(
        mismatches,
        [
            "game-linkable crate acacia enables tooling feature editor-overlay on first-party dependency acacia-app",
            "game-linkable crate acacia enables tooling feature shader-authoring on first-party dependency acacia-shader",
        ]
    );
}

#[test]
fn edge_purity_checks_optional_in_closure_edges() {
    // Optional dependencies are not exempt from the payload check: an optional
    // edge a package selection can still switch on would then unify its
    // features into the game, so its payload is checked while it is off.
    let mismatches = purity(
        &["acacia"],
        &[
            (
                "acacia",
                "[dependencies]\nacacia-vfx = { path = \"../acacia-vfx\" }\n",
            ),
            (
                "acacia-vfx",
                r#"
[dependencies]
acacia-node = { path = "../acacia-node", optional = true, default-features = false, features = ["authoring"] }
"#,
            ),
            ("acacia-node", AUTHORING),
        ],
    );
    assert_eq!(
        mismatches,
        [
            "game-linkable crate acacia-vfx enables tooling feature authoring on first-party dependency acacia-node"
        ]
    );
}

#[test]
fn edge_purity_excludes_vendored_paths_but_checks_renamed_workspace_edges() {
    let scratch = std::env::temp_dir().join(format!("acacia-edge-purity-{}", std::process::id()));
    let root = scratch.join("workspace");
    for directory in [
        root.join("crates/acacia"),
        root.join("crates/acacia-runtime"),
        root.join("crates/acacia-node"),
        scratch.join("vendor/acacia-node"),
    ] {
        std::fs::create_dir_all(directory).unwrap();
    }
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = \"3\"\nmembers = [\"crates/acacia\", \"crates/acacia-runtime\"]\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/acacia/Cargo.toml"),
        "[package]\nname = \"acacia\"\n\
         [dependencies]\n\
         codec = { path = \"../../../vendor/acacia-node\", features = [\"editor\"] }\n\
         node-alias = { path = \"../acacia-node\", optional = true, features = [\"authoring\"] }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/acacia-runtime/Cargo.toml"),
        "[package]\nname = \"acacia-runtime\"\n",
    )
    .unwrap();
    for manifest in [
        root.join("crates/acacia-node/Cargo.toml"),
        scratch.join("vendor/acacia-node/Cargo.toml"),
    ] {
        std::fs::write(
            manifest,
            "[package]\nname = \"acacia-node\"\n[features]\nauthoring = []\neditor = []\n",
        )
        .unwrap();
    }

    let report = edge_feature_purity_contract_report(&root);
    std::fs::remove_dir_all(scratch).unwrap();
    assert_eq!(
        report.unwrap().mismatches,
        [
            "game-linkable crate acacia enables tooling feature authoring on first-party dependency node-alias"
        ]
    );
}

#[test]
fn edge_purity_does_not_follow_unactivated_transitive_optional_edges() {
    // A root's optional dependency is a selectable package entry point. Its
    // normal child remains game-linkable, while its dormant optional helper
    // and that helper's tooling edge do not enter the active closure.
    let mismatches = purity(
        &["acacia"],
        &[
            (
                "acacia",
                "[dependencies]\nacacia-selected = { path = \"../acacia-selected\", optional = true }\n",
            ),
            (
                "acacia-selected",
                r#"
[dependencies]
acacia-runtime-child = { path = "../acacia-runtime-child" }
acacia-dormant-helper = { path = "../acacia-dormant-helper", optional = true }
"#,
            ),
            (
                "acacia-runtime-child",
                r#"
[dependencies]
acacia-node = { path = "../acacia-node", features = ["authoring"] }
"#,
            ),
            (
                "acacia-dormant-helper",
                r#"
[dependencies]
acacia-binary = { path = "../acacia-binary", features = ["authoring"] }
"#,
            ),
            ("acacia-node", AUTHORING),
            ("acacia-binary", AUTHORING),
        ],
    );
    assert_eq!(
        mismatches,
        [
            "game-linkable crate acacia-runtime-child enables tooling feature authoring on first-party dependency acacia-node"
        ]
    );
}

#[test]
fn edge_purity_follows_the_optional_edges_a_game_feature_switches_on() {
    // The shape that let graph authoring into a game: a package feature of the
    // root weakly forwards into its entry crate, whose own feature switches on
    // an optional edge to a crate that turns authoring on below it.
    let mismatches = purity(
        &["acacia-runtime"],
        &[
            (
                "acacia-runtime",
                r#"
[features]
acacia-graph = ["acacia-script-cs?/acacia-graph"]

[dependencies]
acacia-script-cs = { path = "../acacia-script-cs", optional = true }
"#,
            ),
            (
                "acacia-script-cs",
                r#"
[features]
acacia-graph = ["dep:acacia-graph"]

[dependencies]
acacia-graph = { path = "../acacia-graph", optional = true }
"#,
            ),
            (
                "acacia-graph",
                r#"
[dependencies]
acacia-api-desc = { path = "../acacia-api-desc", features = ["authoring"] }
"#,
            ),
            ("acacia-api-desc", AUTHORING),
        ],
    );
    assert_eq!(
        mismatches,
        [
            "game-linkable crate acacia-graph enables tooling feature authoring on first-party dependency acacia-api-desc"
        ]
    );
}

#[test]
fn edge_purity_leaves_a_root_tooling_or_test_feature_to_its_own_builds() {
    // `editor-host` builds the runtime for the editor and `test-support` for
    // its tests, so what they turn on never reaches a game, and neither does
    // an optional dependency only `editor-host` switches on.
    let mismatches = purity(
        &["acacia-runtime"],
        &[
            (
                "acacia-runtime",
                r#"
[features]
editor-host = ["acacia-api-desc/authoring", "acacia-ui?/authoring", "dep:acacia-editor-bridge"]
test-support = ["acacia-ui?/authoring"]

[dependencies]
acacia-api-desc = { path = "../acacia-api-desc" }
acacia-ui = { path = "../acacia-ui", optional = true }
acacia-editor-bridge = { path = "../acacia-editor-bridge", optional = true }
"#,
            ),
            ("acacia-api-desc", AUTHORING),
            ("acacia-ui", AUTHORING),
            (
                "acacia-editor-bridge",
                r#"
[dependencies]
acacia-node = { path = "../acacia-node", features = ["authoring"] }
"#,
            ),
            ("acacia-node", AUTHORING),
        ],
    );
    assert!(mismatches.is_empty(), "{mismatches:?}");
}

#[test]
fn edge_purity_flags_tooling_features_a_turned_on_feature_names() {
    // A selected crate's default turns on a feature that forwards authoring to
    // a dependency and turns on its own editor feature; neither arrives on an
    // edge's inline features. What the editor feature switches on is not
    // followed: the report already names where it came in.
    let mismatches = purity(
        &["acacia"],
        &[
            (
                "acacia",
                "[dependencies]\nacacia-selected = { path = \"../acacia-selected\", optional = true }\n",
            ),
            (
                "acacia-selected",
                r#"
[features]
default = ["helper"]
helper = ["acacia-node/authoring", "editor-overlay"]
editor-overlay = ["dep:acacia-overlay"]

[dependencies]
acacia-node = { path = "../acacia-node" }
acacia-overlay = { path = "../acacia-overlay", optional = true }
"#,
            ),
            (
                "acacia-overlay",
                r#"
[dependencies]
acacia-binary = { path = "../acacia-binary", features = ["authoring"] }
"#,
            ),
            ("acacia-node", AUTHORING),
            ("acacia-binary", AUTHORING),
        ],
    );
    assert_eq!(
        mismatches,
        [
            "game-linkable crate acacia-selected enables tooling feature authoring on first-party dependency acacia-node through its feature helper",
            "game-linkable crate acacia-selected turns on its own tooling feature editor-overlay through its feature helper",
        ]
    );
}

/// A root that selects a crate whose `default` is `selected_default`, over
/// an optional helper whose `extra` switches on a crate that turns authoring
/// on below it.
fn weak_forward_chain(selected_default: &str) -> Vec<String> {
    let selected = format!(
        r#"
[features]
default = [{selected_default}]

[dependencies]
acacia-helper = {{ path = "../acacia-helper", optional = true }}
"#
    );
    purity(
        &["acacia"],
        &[
            (
                "acacia",
                "[dependencies]\nacacia-selected = { path = \"../acacia-selected\", optional = true }\n",
            ),
            ("acacia-selected", &selected),
            (
                "acacia-helper",
                r#"
[features]
extra = ["dep:acacia-tool"]

[dependencies]
acacia-tool = { path = "../acacia-tool", optional = true }
"#,
            ),
            (
                "acacia-tool",
                r#"
[dependencies]
acacia-node = { path = "../acacia-node", features = ["authoring"] }
"#,
            ),
            ("acacia-node", AUTHORING),
        ],
    )
}

#[test]
fn edge_purity_holds_a_weak_forward_until_its_edge_switches_on() {
    // A weak forward alone leaves its dependency dormant.
    let mismatches = weak_forward_chain(r#""acacia-helper?/extra""#);
    assert!(mismatches.is_empty(), "{mismatches:?}");

    // Once another entry switches the dependency on, the waiting forward lands.
    let mismatches = weak_forward_chain(r#""acacia-helper?/extra", "dep:acacia-helper""#);
    assert_eq!(
        mismatches,
        [
            "game-linkable crate acacia-tool enables tooling feature authoring on first-party dependency acacia-node"
        ]
    );
}

#[test]
fn edge_purity_leaves_authoring_a_crate_turns_on_for_its_own_tests() {
    // A package's tests add components through the script harness, which only
    // `authoring` compiles: on a dev-dependency that never reaches a game, and
    // on a normal edge of the same crate it does.
    let runtime = (
        "acacia-runtime",
        "[dependencies]\nacacia-physics2d = { path = \"../acacia-physics2d\" }\n",
    );
    let tests_only = purity(
        &["acacia-runtime"],
        &[
            runtime,
            (
                "acacia-physics2d",
                r#"
[dev-dependencies]
acacia-script-host = { path = "../acacia-script-host", features = ["authoring"] }
"#,
            ),
            ("acacia-script-host", AUTHORING),
        ],
    );
    assert!(tests_only.is_empty(), "{tests_only:?}");

    let linked = purity(
        &["acacia-runtime"],
        &[
            runtime,
            (
                "acacia-physics2d",
                r#"
[dependencies]
acacia-script-host = { path = "../acacia-script-host", features = ["authoring"] }
"#,
            ),
            ("acacia-script-host", AUTHORING),
        ],
    );
    assert_eq!(
        linked,
        [concat!(
            "game-linkable crate acacia-physics2d enables tooling feature authoring ",
            "on first-party dependency acacia-script-host"
        )]
    );
}

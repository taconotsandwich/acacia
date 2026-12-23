//! The editor plays through the play child, so no editor product may build a
//! project's scripts into its own process. The child is the image that links a
//! project's scripts and loads its plugins; the editor only reads the document
//! that image publishes. This test is what keeps that division from eroding
//! one convenient import at a time.
//!
//! The editor app is itself an authored application whose UI runs as a Rust
//! script, so it links the script runtime for that UI. The edge it must never
//! grow is the editor runtime's: `native-play` links the script runtime into
//! the editor runtime for in-process play. The headless CLI has no authored UI
//! and must not reach the script runtime at all.

use std::{collections::BTreeSet, env, path::Path, process::Command};

use acacia_engine_packages::{EnginePackageSpec, catalog};
use cargo_metadata::MetadataCommand;

/// The script runtime a project's scripts link against.
const SCRIPT_RUNTIME: &str = "acacia-script-host";

/// The crate whose edge to the script runtime is in-process play.
const EDITOR_RUNTIME: &str = "acacia-editor-runtime";

/// The editor the user runs.
const EDITOR_APP: &str = "acacia-editor-app";

/// The headless editor.
const EDITOR_CLI: &str = "acacia-editor-cli";

/// The image that is meant to link the script runtime and play in process,
/// used as this test's positive control.
const PLAY_CHILD: &str = "acacia-play-child";

/// The crate that builds `acacia-import-worker` and hosts the import pipeline.
const IMPORT_CRATE: &str = "acacia-import";

/// The player build crate that links the shader compilers, used as the positive
/// control for the play child shader-compiler contract.
const BUILD_CRATE: &str = "acacia-build";

/// The feature that opts an import host into Stage 2 shader/material
/// compilation, used as the worker-isolation test's positive control.
const IMPORT_SHADER_COMPILER_FEATURE: &str = "shader-compiler";

/// Suffix shared by every build-time shader compiler crate.
const SHADER_AOT_SUFFIX: &str = "-shader-aot";

#[test]
fn the_editor_app_does_not_play_projects_in_process() {
    let root = workspace_root();

    // The control runs first: the play child turns native play on, so its
    // editor runtime must show up depending on the script runtime, or this
    // test cannot see the edge in any tree.
    let control = script_runtime_dependents(&root, PLAY_CHILD);
    assert!(
        control.iter().any(|name| name == EDITOR_RUNTIME),
        "{PLAY_CHILD} enables native play, so {EDITOR_RUNTIME} must depend on \
         {SCRIPT_RUNTIME} in its tree; reading it as clean means this test cannot see \
         the edge:\n{control:?}"
    );

    let dependents = script_runtime_dependents(&root, EDITOR_APP);
    assert!(
        !dependents.iter().any(|name| name == EDITOR_RUNTIME),
        "{EDITOR_APP} must not enable {EDITOR_RUNTIME}'s native play: the editor drives \
         play over IPC, while {PLAY_CHILD} is the image that links a project's scripts. \
         {SCRIPT_RUNTIME} dependents: {dependents:?}"
    );
}

#[test]
fn the_headless_editor_does_not_link_the_script_runtime() {
    let root = workspace_root();

    // The control runs first. A tree this test cannot parse would report every
    // closure as clean, so the assertion below means nothing until a tree that
    // does name the script runtime is shown to name it.
    let control = dependency_tree(&root, PLAY_CHILD);
    let named = lines_naming(&control, SCRIPT_RUNTIME);
    assert!(
        !named.is_empty(),
        "{PLAY_CHILD} links {SCRIPT_RUNTIME} directly, so its tree must name it; \
         reading it as clean means this test cannot see the crate in any tree:\n{control}"
    );

    let tree = dependency_tree(&root, EDITOR_CLI);
    let offenders = lines_naming(&tree, SCRIPT_RUNTIME);
    assert!(
        offenders.is_empty(),
        "{EDITOR_CLI} must not reach {SCRIPT_RUNTIME}: it has no authored UI and reads the \
         script manifest document, while {PLAY_CHILD} is the image that links the script \
         runtime. Found {offenders:?}"
    );
}

#[test]
fn the_import_worker_does_not_link_shader_aot_compilers() {
    let root = workspace_root();

    // The positive control enables the pipeline's Stage 2 compiler feature so
    // we prove this check actually detects `*-shader-aot` crates in the tree.
    let control = cargo_tree(
        &root,
        IMPORT_CRATE,
        &[
            "--no-default-features",
            "--features",
            IMPORT_SHADER_COMPILER_FEATURE,
            "--prefix",
            "none",
        ],
    );
    let control_aot = lines_ending_with(&control, SHADER_AOT_SUFFIX);
    assert!(
        !control_aot.is_empty(),
        "{IMPORT_CRATE} with {IMPORT_SHADER_COMPILER_FEATURE} links Stage 2 shader compilers, \
         so its tree must name a *{SHADER_AOT_SUFFIX} crate; reading it as clean means this \
         test cannot see the edge:\n{control}"
    );

    let worker_configs: &[(&str, &[&str])] = &[
        ("default + import-worker", &["--features", "import-worker"]),
        (
            "no-default + import-worker + acacia-rendering",
            &["--no-default-features", "--features", "import-worker,acacia-rendering"],
        ),
        (
            "default + import-worker-fixtures",
            &["--features", "import-worker-fixtures"],
        ),
    ];
    for (label, feature_args) in worker_configs {
        let mut args = feature_args.to_vec();
        args.extend(["--prefix", "none"]);
        let tree = cargo_tree(&root, IMPORT_CRATE, &args);
        let offenders = lines_ending_with(&tree, SHADER_AOT_SUFFIX);
        assert!(
            offenders.is_empty(),
            "acacia-import-worker ({label}) must not reach any *{SHADER_AOT_SUFFIX} crate: \
             Stage 2 compilation runs in the pipeline host, never inside the worker process. \
             Found {offenders:?}"
        );
    }
}

#[test]
fn the_play_child_does_not_link_shader_aot_compilers() {
    let root = workspace_root();

    // The positive control runs first: `acacia-build` links the shader
    // compilers, so its normal tree must name `acacia-shader-aot` and
    // `acacia-rendering-shader-aot`, or this test cannot see the edge.
    let control = dependency_tree(&root, BUILD_CRATE);
    for expected in ["acacia-shader-aot", "acacia-rendering-shader-aot"] {
        assert!(
            !lines_naming(&control, expected).is_empty(),
            "{BUILD_CRATE} links {expected}, so its tree must name it; \
             reading it as clean means this test cannot see the edge:\n{control}"
        );
    }
    assert!(
        !lines_ending_with(&control, SHADER_AOT_SUFFIX).is_empty(),
        "{BUILD_CRATE} links *{SHADER_AOT_SUFFIX} crates, so its tree must name them:\n{control}"
    );

    let tree = dependency_tree(&root, PLAY_CHILD);
    let offenders = lines_ending_with(&tree, SHADER_AOT_SUFFIX);
    assert!(
        offenders.is_empty(),
        "{PLAY_CHILD} must not reach any *{SHADER_AOT_SUFFIX} crate (including \
         acacia-shader-aot and acacia-rendering-shader-aot): Play reads compiled shader \
         libraries from the project import store instead of compiling shaders. Found {offenders:?}"
    );
}

fn workspace_root() -> std::path::PathBuf {
    MetadataCommand::new()
        .exec()
        .expect("cargo metadata should describe the workspace")
        .workspace_root
        .into_std_path_buf()
}

/// The normal-dependency tree of one package, one dependency per line.
///
/// `cargo metadata` cannot answer this question. It resolves features across
/// the whole workspace at once, so `acacia-play-child`'s `native-play` turns on
/// the editor runtime's optional `acacia-script-host` edge and a walk of that
/// graph reports the crate for every editor product as well. `cargo tree -p`
/// resolves for the selected package alone, which is the graph the product is
/// actually built with.
fn dependency_tree(root: &Path, package: &str) -> String {
    cargo_tree(root, package, &["--prefix", "none"])
}

/// The packages in one package's normal-dependency graph that depend directly
/// on the script runtime.
fn script_runtime_dependents(root: &Path, package: &str) -> Vec<String> {
    cargo_tree(root, package, &["-i", SCRIPT_RUNTIME, "--prefix", "depth"])
        .lines()
        .filter_map(|line| line.strip_prefix('1')?.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

fn cargo_tree(root: &Path, package: &str, args: &[&str]) -> String {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output = Command::new(&cargo)
        .current_dir(root)
        .args(["tree", "-p", package, "-e", "normal"])
        .args(args)
        .output()
        .unwrap_or_else(|err| panic!("{cargo} tree -p {package} should run: {err}"));
    assert!(
        output.status.success(),
        "cargo tree -p {package} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("cargo tree should print utf-8")
}

/// The lines of a tree whose package name is exactly `package`.
///
/// Each line reads `<name> v<version> (<source>)`, so the name is the first
/// word: comparing the whole word keeps crates whose names merely begin the
/// same from counting as a hit.
fn lines_naming<'a>(tree: &'a str, package: &str) -> Vec<&'a str> {
    tree.lines()
        .filter(|line| line.split_whitespace().next() == Some(package))
        .collect()
}

fn lines_ending_with<'a>(tree: &'a str, suffix: &str) -> Vec<&'a str> {
    tree.lines()
        .filter(|line| {
            line.split_whitespace()
                .next()
                .is_some_and(|name| name.ends_with(suffix))
        })
        .collect()
}

#[test]
fn play_child_project_tests_do_not_force_optional_project_switches() {
    let metadata = MetadataCommand::new()
        .no_deps()
        .exec()
        .expect("cargo metadata should describe the workspace");
    let root = metadata.workspace_root.into_std_path_buf();
    let play_child = metadata
        .packages
        .iter()
        .find(|package| package.name == PLAY_CHILD)
        .expect("acacia-play-child must be a workspace member");
    let mut package_features: Vec<&str> = play_child
        .features
        .keys()
        .map(String::as_str)
        .filter(|feature| feature.starts_with("editor-package-"))
        .collect();
    package_features.sort_unstable();
    assert!(
        !package_features.is_empty(),
        "{PLAY_CHILD} must declare editor-package-* features"
    );

    let mut base = vec!["project-tests", "dimension-2d", "dimension-3d"];
    base.extend(package_features);
    let switches_off = base.join(",");
    let switches_on = format!("{switches_off},node-references,input-maps");

    // Positive control first: enabling the project switches must show both
    // target features in the resolved graph, or this test cannot see them.
    let control_node = cargo_feature_tree(&root, PLAY_CHILD, &switches_on, "acacia-node");
    assert!(
        control_node.contains("acacia-node feature \"node-references\""),
        "{PLAY_CHILD} with node-references enabled must activate acacia-node/node-references:\n{control_node}"
    );
    let control_runtime = cargo_feature_tree(&root, PLAY_CHILD, &switches_on, "acacia-runtime");
    assert!(
        control_runtime.contains("acacia-runtime feature \"input-maps\""),
        "{PLAY_CHILD} with input-maps enabled must activate acacia-runtime/input-maps:\n{control_runtime}"
    );

    let node_tree = cargo_feature_tree(&root, PLAY_CHILD, &switches_off, "acacia-node");
    assert!(
        !node_tree.contains("acacia-node feature \"node-references\""),
        "{PLAY_CHILD} with project-tests and switches off must not activate \
         acacia-node/node-references:\n{node_tree}"
    );
    let runtime_tree = cargo_feature_tree(&root, PLAY_CHILD, &switches_off, "acacia-runtime");
    assert!(
        !runtime_tree.contains("acacia-runtime feature \"input-maps\""),
        "{PLAY_CHILD} with project-tests and switches off must not activate \
         acacia-runtime/input-maps:\n{runtime_tree}"
    );
}

/// The `acacia-runtime` features a project's `[build.features]` turns off, with
/// the crate and feature each one compiles in.
const SWITCHED_FEATURES: &[(&str, &str, &str)] = &[
    ("submit-validation", "acacia-gpu", "submit-validation"),
    ("submit-validation", "acacia-rhi-ash", "submit-validation"),
    ("runtime-codecs", "acacia-image", "codecs"),
    ("platform-accessibility", "acacia-winit", "accessibility"),
    ("linux-x11", "acacia-winit", "x11"),
    ("linux-wayland", "acacia-winit", "wayland"),
    ("linux-decorations", "acacia-winit", "wayland-decorations"),
];

#[test]
fn a_game_with_every_package_leaves_the_switched_off_features_out() {
    let root = workspace_root();
    let runtime = package_features(|package| package.runtime_features);
    let facade = package_features(|package| package.facade_features);

    // The control runs first: with the switches on, the same graph shows what
    // each one compiles in, or the assertion below sees nothing.
    let mut switched_on = runtime.clone();
    switched_on.extend(SWITCHED_FEATURES.iter().map(|(switch, ..)| *switch));
    let control = linux_features(&root, "acacia-runtime", &switched_on);
    for &(switch, dependency, feature) in SWITCHED_FEATURES {
        assert!(
            control.contains(&(dependency.to_string(), feature.to_string())),
            "acacia-runtime with {switch} must compile {dependency} with {feature}"
        );
    }

    let mut rust_scripts = facade;
    rust_scripts.extend(["std", "script"]);
    for (package, features) in [("acacia-runtime", runtime), ("acacia", rust_scripts)] {
        let compiled = linux_features(&root, package, &features);
        for &(switch, dependency, feature) in SWITCHED_FEATURES {
            assert!(
                !compiled.contains(&(dependency.to_string(), feature.to_string())),
                "{package} compiles {dependency} with {feature} for a game that switched {switch} \
                 off: every dependency on {dependency} needs `default-features = false`"
            );
        }
    }
}

/// The features every engine package turns on in one of a game's crates.
fn package_features(features: fn(&EnginePackageSpec) -> &'static [&'static str]) -> Vec<&'static str> {
    catalog().iter().flat_map(features).copied().collect()
}

/// Every crate of a Linux game's graph from `package`, without defaults, with
/// each feature it is compiled with.
fn linux_features(root: &Path, package: &str, features: &[&str]) -> BTreeSet<(String, String)> {
    let tree = cargo_tree(
        root,
        package,
        &[
            "--target",
            "x86_64-unknown-linux-gnu",
            "--no-default-features",
            "--features",
            &features.join(","),
            "--prefix",
            "none",
            "--format",
            "{p}|{f}",
        ],
    );
    tree.lines()
        .filter_map(|line| line.split_once('|'))
        .flat_map(|(package, features)| {
            let name = package.split_whitespace().next().unwrap_or_default();
            // The mark of a crate the tree has shown already.
            let features = features.trim_end_matches(" (*)");
            features
                .split(',')
                .map(move |feature| (name.to_string(), feature.to_string()))
        })
        .collect()
}

fn cargo_feature_tree(root: &Path, package: &str, features: &str, target: &str) -> String {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output = Command::new(&cargo)
        .current_dir(root)
        .args([
            "tree",
            "--locked",
            "-p",
            package,
            "--no-default-features",
            "--features",
            features,
            "-e",
            "features,no-dev",
            "-i",
            target,
            "--depth",
            "2",
        ])
        .output()
        .unwrap_or_else(|err| panic!("{cargo} tree -p {package} should run: {err}"));
    assert!(
        output.status.success(),
        "cargo tree -p {package} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("cargo tree should print utf-8")
}

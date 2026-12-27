use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use super::*;
use crate::test_support::{catalog_step, owned};

/// Catalog crates and how they depend on each other: the tween crate with
/// audio and UI adapters, a host whose defaults turn packages on, and an
/// editor crate.
const MEMBERS: &[(&str, &str)] = &[
    ("acacia-core", ""),
    ("acacia-input-core", ""),
    (
        "acacia-script-rs",
        r#"
[dependencies]
acacia-input-core = { path = "../acacia-input-core" }
"#,
    ),
    (
        "acacia-tween",
        r#"
[features]
audio = ["dep:acacia-audio"]
ui = ["dep:acacia-ui"]
script-bridge = ["acacia-audio?/script-bridge"]

[dependencies]
acacia-core = { path = "../acacia-core" }
acacia-audio = { path = "../acacia-audio", optional = true }
acacia-ui = { path = "../acacia-ui", optional = true }
"#,
    ),
    (
        "acacia-audio",
        r#"
[features]
script-bridge = []

[dependencies]
acacia-core = { path = "../acacia-core" }

[dev-dependencies]
acacia-ui = { path = "../acacia-ui" }
"#,
    ),
    ("acacia-ui", ""),
    ("acacia-render2d", ""),
    ("acacia-physics2d", ""),
    (
        "acacia-animation-core",
        r#"
[features]
physics = ["dep:acacia-physics2d"]
audio = ["dep:acacia-audio"]

[dependencies]
acacia-physics2d = { path = "../acacia-physics2d", optional = true }
acacia-audio = { path = "../acacia-audio", optional = true }
"#,
    ),
    (
        "acacia-runtime",
        r#"
[features]
default = ["audio", "tween", "render2d"]
audio = ["dep:acacia-audio"]
tween = ["dep:acacia-tween"]
render2d = ["dep:acacia-render2d"]

[dependencies]
acacia-core = { path = "../acacia-core" }
acacia-audio = { path = "../acacia-audio", optional = true }
acacia-tween = { path = "../acacia-tween", optional = true }
acacia-render2d = { path = "../acacia-render2d", optional = true }
"#,
    ),
    (
        "acacia-audio-session-editor",
        r#"
[dependencies]
acacia-audio = { path = "../acacia-audio" }
acacia-editor = { path = "../acacia-editor" }
"#,
    ),
    (
        "acacia-editor",
        r#"
[dependencies]
acacia-ui = { path = "../acacia-ui" }
"#,
    ),
];

fn workspace() -> CargoWorkspace {
    let root = Path::new("/fixture");
    let listed = MEMBERS
        .iter()
        .map(|(name, _)| format!("\"crates/{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let mut files = BTreeMap::from([(root.join("Cargo.toml"), format!("[workspace]\nmembers = [{listed}]\n"))]);
    for (name, manifest) in MEMBERS {
        files.insert(
            root.join("crates").join(name).join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\n{manifest}"),
        );
    }
    CargoWorkspace::read_with(root, |path| {
        files
            .get(path)
            .cloned()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, format!("no {}", path.display())))
    })
    .unwrap()
}

fn step(command: &str, named: &[&str]) -> CatalogStep {
    CatalogStep {
        packages: owned(named),
        ..catalog_step("fixture.step", None, &command.split(' ').collect::<Vec<_>>())
    }
}

fn check(command: &str, named: &[&str]) -> StepPackages {
    check_step(&workspace(), &step(command, named)).expect("a cargo step")
}

fn ids(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn passes(command: &str, named: &[&str]) -> StepPackages {
    let packages = check(command, named);
    assert!(
        packages.problems.is_empty(),
        "`{command}` naming {named:?}: {:?}",
        packages.problems
    );
    packages
}

/// The problems of a step that breaks the rule, one of them containing
/// `expected`.
fn fails(command: &str, named: &[&str], expected: &str) -> StepPackages {
    let packages = check(command, named);
    assert!(
        packages.problems.iter().any(|problem| problem.contains(expected)),
        "`{command}` naming {named:?}: expected `{expected}` in {:?}",
        packages.problems
    );
    packages
}

#[test]
fn a_step_within_its_own_package_passes() {
    let packages = passes("cargo test -p acacia-tween --locked", &[]);

    assert_eq!(packages.selected, ["acacia-tween"]);
    assert_eq!(packages.on, ids(&["acacia-tweening"]));
    assert_eq!(packages.own, ids(&["acacia-core", "acacia-tweening"]));
    assert!(packages.extra.is_empty());
}

#[test]
fn a_step_names_the_one_adapter_it_turns_on() {
    let packages = passes(
        "cargo test -p acacia-tween --features audio --locked",
        &["acacia-audio"],
    );
    assert_eq!(packages.on, ids(&["acacia-audio", "acacia-tweening"]));
    assert_eq!(packages.extra, ids(&["acacia-audio"]));

    let unnamed = fails(
        "cargo test -p acacia-tween --features audio --locked",
        &[],
        "it turns on acacia-audio, which it neither owns nor names",
    );
    assert!(unnamed.problems[0].contains("name them in `packages=`"));
}

#[test]
fn a_shared_crate_and_one_named_package_pass() {
    let command = "cargo build -p acacia-animation-core --no-default-features --features physics --locked";
    let packages = passes(command, &["acacia-physics2d"]);
    assert!(packages.own.contains("acacia-animation2d"));
    assert!(packages.own.contains("acacia-animation3d"));
    assert!(packages.own.contains("acacia-tilemap"));

    let unnamed = fails(command, &[], "it turns on acacia-physics2d");
    assert!(unnamed.problems[0].contains("name them in `packages=`"));
}

#[test]
fn terrain2d_feature_forwarding_keeps_the_3d_package_off() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let workspace = CargoWorkspace::read(&root).unwrap();
    let mut selection = FeatureSelection {
        default_features: false,
        ..FeatureSelection::default()
    };
    selection
        .features
        .extend(["acacia-terrain2d", "acacia-physics2d"].map(str::to_owned));
    let compiled = workspace.compiled_crates(&["acacia"], &selection, true).unwrap();
    assert!(compiled["acacia-terrain2d"].contains("render-2d"));
    assert!(compiled["acacia-terrain2d"].contains("physics-2d"));
    assert!(!compiled.contains_key("acacia-terrain"));
    assert!(!compiled["acacia"].contains("acacia-terrain3d"));
    assert!(!compiled.contains_key("acacia-render3d"));
}

#[test]
fn tilemap3d_feature_forwarding_keeps_the_2d_package_off() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let workspace = CargoWorkspace::read(&root).unwrap();
    let mut selection = FeatureSelection {
        default_features: false,
        ..FeatureSelection::default()
    };
    selection
        .features
        .extend(["acacia-tilemap3d", "acacia-physics3d"].map(str::to_owned));
    let compiled = workspace.compiled_crates(&["acacia"], &selection, true).unwrap();
    assert!(compiled["acacia-tilemap3d"].contains("render-3d"));
    assert!(compiled["acacia-tilemap3d"].contains("physics-3d"));
    assert!(compiled.contains_key("acacia-tilemap-core"));
    assert!(!compiled.contains_key("acacia-tilemap"));
    assert!(!compiled["acacia"].contains("acacia-tilemap"));
    assert!(!compiled.contains_key("acacia-animation2d"));
    assert!(!compiled.contains_key("acacia-render2d"));
    assert!(!compiled.contains_key("acacia-tween"));
}

#[test]
fn a_shared_crate_and_two_named_packages_still_fail() {
    let packages = fails(
        "cargo build -p acacia-animation-core --no-default-features --features physics,audio --locked",
        &["acacia-physics2d", "acacia-audio"],
        "a step tests one package or the meeting of two",
    );
    assert_eq!(packages.problems.len(), 1, "{:?}", packages.problems);
}

#[test]
fn a_step_of_crates_no_optional_package_owns_names_two() {
    passes(
        "cargo test -p acacia-runtime --no-default-features --features audio,tween --locked",
        &["acacia-audio", "acacia-tweening"],
    );
}

#[test]
fn a_step_testing_three_packages_fails() {
    fails(
        "cargo test -p acacia-runtime --no-default-features --features audio,tween,render2d",
        &["acacia-audio", "acacia-tweening", "acacia-rendering2d"],
        "it tests acacia-audio,acacia-rendering2d,acacia-tweening",
    );
    let adapters = fails(
        "cargo test -p acacia-tween --features audio,ui",
        &["acacia-audio", "acacia-ui"],
        "it tests acacia-audio,acacia-tweening,acacia-ui",
    );
    assert_eq!(adapters.problems.len(), 1, "{:?}", adapters.problems);
}

#[test]
fn a_stale_name_fails() {
    fails(
        "cargo test -p acacia-tween",
        &["acacia-audio"],
        "its command does not turn on acacia-audio",
    );
}

#[test]
fn every_passes_and_a_workspace_step_must_say_it() {
    passes("cargo test -p acacia-runtime", &[EVERY_PACKAGE]);
    passes("cargo test --workspace --locked", &[EVERY_PACKAGE]);
    fails(
        "cargo test --workspace --locked",
        &[],
        "it compiles the whole workspace: say `packages=every`",
    );
}

#[test]
fn a_host_whose_defaults_turn_packages_on_fails_without_no_default_features() {
    let packages = fails(
        "cargo test -p acacia-runtime --locked",
        &[],
        "it turns on acacia-audio,acacia-rendering2d,acacia-tweening",
    );
    assert_eq!(packages.own, ids(&["acacia-core"]));
    assert_eq!(
        packages.extra,
        ids(&["acacia-audio", "acacia-rendering2d", "acacia-tweening"])
    );

    let lean = passes("cargo test -p acacia-runtime --no-default-features --locked", &[]);
    assert!(lean.on.is_empty());
}

#[test]
fn a_weak_dependency_feature_turns_no_package_on() {
    let packages = passes("cargo test -p acacia-tween --features script-bridge", &[]);

    assert_eq!(packages.on, ids(&["acacia-tweening"]));
}

#[test]
fn development_dependencies_count_when_the_command_builds_tests() {
    passes("cargo build -p acacia-audio --locked", &[]);
    passes("cargo run -p acacia-audio --locked -- play", &[]);
    fails(
        "cargo build -p acacia-audio --all-targets --locked",
        &[],
        "it turns on acacia-ui",
    );
    fails(
        "cargo nextest run -p acacia-audio --locked",
        &[],
        "it turns on acacia-ui",
    );
}

#[test]
fn an_editor_crate_owns_the_editor_package() {
    let packages = passes("cargo test -p acacia-audio-session-editor --locked", &[]);

    assert!(packages.own.contains("acacia-editor"));
    assert!(packages.own.contains("acacia-ui"));
}

#[test]
fn the_rule_reads_cargo_through_its_wrapper_and_skips_other_tools() {
    let workspace = workspace();
    let wrapped = check(
        ".config/just/android-ndk cargo clippy -p acacia-tween --features audio --locked -- -D warnings",
        &[],
    );
    assert_eq!(wrapped.extra, ids(&["acacia-audio"]));
    for command in [
        "dotnet test engine/Acacia.Tests",
        "cargo fmt --all --check",
        ".config/just/require-produced target/out.json",
    ] {
        assert_eq!(check_step(&workspace, &step(command, &[])), None, "{command}");
    }
    fails(
        "cargo test -p acacia-tween --features missing",
        &[],
        "resolve its features: no selected crate has feature missing",
    );
}

#[test]
fn a_crate_shared_with_required_package_turns_no_optional_owner_on() {
    let packages = passes("cargo test -p acacia-script-rs --locked", &[]);

    assert_eq!(packages.own, ids(&["acacia-core"]));
    assert!(packages.on.is_empty());
}

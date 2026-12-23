use std::collections::BTreeSet;

mod fixture;
mod metadata;

use fixture::{
    CargoAction, assert_imports_only_acacia, crates_root, declared_facade_features, execute_probe,
    facade_owned_declaration_count,
};
use metadata::REVIEWED_FACADE_FEATURES;

const CORE_SENTINEL: &str = "acacia-rust-facade-core-ok";
const TESTING_SENTINEL: &str = "acacia-rust-facade-testing-ok 2 1";
const INPUT_CONTROLS_SENTINEL: &str = "Gameplay/Jump Gameplay/Steer Gameplay true\n";

#[test]
#[ignore = "compiles a standalone core-only facade probe crate offline; run by fast.rust-facade"]
fn core_only_rust_crate_uses_acacia_through_one_dependency() {
    let execution = execute_probe(false, &[], "core.rs", CargoAction::Run);
    let crates = crates_root();
    assert_eq!(
        execution.stdout,
        format!("{CORE_SENTINEL}\n").as_bytes(),
        "unexpected core probe stdout: {:?}",
        String::from_utf8_lossy(&execution.stdout)
    );
    execution.metadata.assert_only_direct_first_party_dependency(&crates);
    execution.metadata.assert_core_purity(&crates);
}

#[test]
#[ignore = "compiles a standalone default-features facade probe crate offline; run by fast.rust-facade"]
fn default_facade_exposes_windowed_3d_lane() {
    let execution = execute_probe(true, &[], "default.rs", CargoAction::Build);
    execution.metadata.assert_default_projection();
    execution
        .metadata
        .assert_repository_first_party_provenance(&crates_root());
}

#[test]
#[ignore = "compiles an isolated 2D facade probe crate offline; run by fast.rust-facade"]
fn dimension_2d_facade_selection_stays_isolated() {
    let execution = execute_probe(
        false,
        &["acacia-rendering2d", "acacia-physics2d"],
        "dimension_2d.rs",
        CargoAction::Build,
    );
    assert_imports_only_acacia(&execution.source);
    execution.metadata.assert_dimension_closure(
        &["acacia-rendering2d", "acacia-physics2d"],
        &["acacia-rendering3d", "acacia-physics3d"],
    );
}

#[test]
#[ignore = "compiles an isolated 3D facade probe crate offline; run by fast.rust-facade"]
fn dimension_3d_facade_selection_stays_isolated() {
    let execution = execute_probe(
        false,
        &["acacia-rendering3d", "acacia-physics3d"],
        "dimension_3d.rs",
        CargoAction::Build,
    );
    assert_imports_only_acacia(&execution.source);
    execution.metadata.assert_dimension_closure(
        &["acacia-rendering3d", "acacia-physics3d"],
        &["acacia-rendering2d", "acacia-physics2d"],
    );
}

/// An importer and editor plugin names `acacia` alone for its API, and its
/// features leave the script API off, so the plugin loads as a library.
#[test]
#[ignore = "compiles an importer and editor plugin API probe crate offline; run by fast.rust-facade"]
fn importer_and_editor_plugins_reach_their_api_through_the_facade() {
    let execution = execute_probe(false, &["editor-assets", "editor"], "plugin_api.rs", CargoAction::Build);
    assert_imports_only_acacia(&execution.source);
    execution
        .metadata
        .assert_only_direct_first_party_dependency(&crates_root());
    execution.metadata.assert_facade_feature_off("script");
}

/// An editor plugin that turns on `script` declares its windows, panels,
/// inspectors, tools, previews and processors with the editor macros, whose
/// expansions name the facade alone.
#[test]
#[ignore = "compiles an editor macro probe crate offline; run by fast.rust-facade"]
fn editor_plugin_macros_expand_through_the_facade() {
    let execution = execute_probe(false, &["editor", "script"], "editor_macros.rs", CargoAction::Build);
    assert_imports_only_acacia(&execution.source);
    execution
        .metadata
        .assert_only_direct_first_party_dependency(&crates_root());
}

/// A game's tests drive its scripts and declare their cases through
/// `acacia::testing`, which `test-harness` turns on with the script API they
/// run: `#[acacia_test]` expands through the facade alone.
#[test]
#[ignore = "compiles and runs a testing probe crate offline; run by fast.rust-facade"]
fn game_tests_drive_their_scripts_and_declare_cases_through_the_facade() {
    let execution = execute_probe(false, &["test-harness"], "testing.rs", CargoAction::Run);
    assert_eq!(
        execution.stdout,
        format!("{TESTING_SENTINEL}\n").as_bytes(),
        "unexpected testing probe stdout: {:?}",
        String::from_utf8_lossy(&execution.stdout)
    );
    assert_imports_only_acacia(&execution.source);
    execution
        .metadata
        .assert_only_direct_first_party_dependency(&crates_root());
}

/// A game's `#[controls]` expands to the facade's paths, so a crate that
/// names `acacia` alone builds the typed controls of its input asset.
#[test]
#[ignore = "compiles and runs an input controls probe crate offline; run by fast.rust-facade"]
fn game_controls_expand_through_the_facade() {
    let execution = execute_probe(false, &["acacia-input"], "input_controls.rs", CargoAction::Run);
    assert_eq!(
        execution.stdout,
        INPUT_CONTROLS_SENTINEL.as_bytes(),
        "unexpected input controls probe stdout: {:?}",
        String::from_utf8_lossy(&execution.stdout)
    );
    assert_imports_only_acacia(&execution.source);
    execution
        .metadata
        .assert_only_direct_first_party_dependency(&crates_root());
}

#[test]
#[ignore = "compiles the full facade surface probe crate offline; run by fast.rust-facade"]
fn every_facade_module_exposes_an_existing_engine_api() {
    let declared = declared_facade_features();
    let reviewed: BTreeSet<String> = REVIEWED_FACADE_FEATURES
        .iter()
        .map(|feature| (*feature).to_owned())
        .collect();
    assert_eq!(
        declared, reviewed,
        "declared facade acacia-* features diverged from reviewed set"
    );

    let features = [REVIEWED_FACADE_FEATURES, &["std", "script"]].concat();
    let execution = execute_probe(false, &features, "surface.rs", CargoAction::Build);
    let crates = crates_root();
    assert_imports_only_acacia(&execution.source);
    execution.metadata.assert_reviewed_surface_features();
    execution.metadata.assert_only_direct_first_party_dependency(&crates);
    assert_eq!(
        facade_owned_declaration_count(),
        0,
        "facade src/lib.rs must contain no implementation declarations"
    );
    execution.metadata.assert_feature_and_package_purity(&crates);
}

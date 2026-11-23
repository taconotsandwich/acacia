use std::collections::BTreeMap;
use std::path::Path;

use super::cargo_manifest::{CargoDependencyInfo, CargoManifestInfo, read_target_feature_names};
use super::contracts::{
    CrateActivation, activated_crate_target, activated_engine_dependencies, crate_ownership_map,
    crate_ownership_mismatches, engine_dependency_reachable, package_dependency_closure,
    package_dependency_closure_for_context, package_features_for_context,
};
use super::*;
use crate::{
    cargo_features_for_package, catalog, editor_build_profile_root,
    generated_cargo_feature_entries_for_package, package_spec,
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn engine_package_contract_report_is_clean_for_workspace() {
    let root = workspace_root();
    let reports = engine_package_contract_report(&root).unwrap();
    let mismatches = reports
        .iter()
        .flat_map(|report| {
            report
                .mismatches
                .iter()
                .map(move |mismatch| format!("{}: {mismatch}", report.name))
        })
        .collect::<Vec<_>>();

    assert!(
        mismatches.is_empty(),
        "engine package contract mismatches:\n{}",
        mismatches.join("\n")
    );
    assert!(
        reports
            .iter()
            .any(|report| report.name == "engine-dependency-model"),
        "contract report should include engine-dependency-model"
    );
    assert!(
        reports
            .iter()
            .any(|report| report.name == "crate-ownership-closure"),
        "contract report should include crate-ownership-closure"
    );
    assert!(
        reports
            .iter()
            .any(|report| report.name == "managed-server-headlessness"),
        "contract report should include managed-server-headlessness"
    );
}

#[test]
fn engine_package_sync_reports_are_clean_without_write() {
    let root = workspace_root();
    let reports = engine_package_sync_reports(&root, false).unwrap();
    let mismatches = reports
        .iter()
        .flat_map(|report| {
            report
                .mismatches
                .iter()
                .map(move |mismatch| format!("{}: {mismatch}", report.name))
        })
        .collect::<Vec<_>>();

    assert!(
        reports.iter().all(|report| !report.updated),
        "check mode should not update manifests"
    );
    assert!(
        reports.iter().any(|report| report.name == "editor-app"),
        "sync reports should include editor-app Cargo features"
    );
    assert!(
        mismatches.is_empty(),
        "engine package sync mismatches:\n{}",
        mismatches.join("\n")
    );
}

#[test]
fn generated_context_features_cover_catalog_package_surface() {
    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let generated = generated_cargo_features_for_context(context.context)
            .into_iter()
            .map(|feature| feature.name)
            .collect::<BTreeSet<_>>();

        for spec in catalog() {
            for feature in package_features_for_context(spec, context.context) {
                assert!(
                    generated.contains(*feature),
                    "{} generated features must include catalog package {} feature {}",
                    context.name,
                    spec.id,
                    feature
                );
            }
        }
    }
}

#[test]
fn editor_runtime_world_hydration_tracks_rendering_and_animation_packages() {
    let rendering_entries = generated_cargo_feature_entries_for_package(
        CargoFeatureContext::EditorRuntime,
        "acacia-rendering3d",
    );
    assert!(
        rendering_entries
            .iter()
            .any(|i| i == "dep:acacia-world-hydrate")
    );

    let animation_entries = generated_cargo_feature_entries_for_package(
        CargoFeatureContext::EditorRuntime,
        "acacia-animation3d",
    );
    assert!(
        animation_entries
            .iter()
            .any(|i| i == "acacia-world-hydrate?/animation3d")
    );
}

#[test]
fn engine_dependency_model_checks_forwarded_features_on_package_id_crates() {
    let package_ids = catalog()
        .iter()
        .map(|spec| spec.id)
        .collect::<BTreeSet<_>>();
    assert!(package_ids.contains("acacia-tilemap"));

    let target = activated_crate_target("acacia-tilemap?/ffi", &package_ids);
    assert_eq!(target, Some(("acacia-tilemap", Some("ffi"), true)));
    assert!(
        activated_crate_target("dep:acacia-tilemap", &package_ids).is_none(),
        "only a bare primary-crate activation is redundant with source-crate validation"
    );

    let pre_fix_tilemap = CargoManifestInfo {
        features: BTreeMap::from([
            ("ffi".to_string(), vec!["render".to_string()]),
            ("render".to_string(), vec!["dep:acacia-render".to_string()]),
        ]),
        dependencies: BTreeMap::from([(
            "acacia-render".to_string(),
            CargoDependencyInfo {
                optional: true,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        )]),
        build_dependencies: BTreeMap::new(),
    };
    let activated = activated_engine_dependencies(
        &pre_fix_tilemap,
        &package_ids,
        CrateActivation::Feature(target.unwrap().1.unwrap()),
    );
    assert_eq!(activated, BTreeSet::from(["acacia-render".to_string()]));

    let owners = crate_ownership_map();
    let mut tilemap_managed =
        package_dependency_closure_for_context("acacia-tilemap", CargoFeatureContext::ScriptingFfi);
    tilemap_managed.insert("acacia-tilemap");
    assert!(
        !engine_dependency_reachable("acacia-render", &tilemap_managed, &owners),
        "Tilemap's managed-requires opt-out must keep its former ffi -> render leak observable"
    );

    let mut render2d_managed = package_dependency_closure_for_context(
        "acacia-rendering2d",
        CargoFeatureContext::ScriptingFfi,
    );
    render2d_managed.insert("acacia-rendering2d");
    assert!(
        engine_dependency_reachable("acacia-render", &render2d_managed, &owners),
        "render2d inherits its client render requirement in the managed context"
    );
}

#[test]
fn engine_dependency_model_catches_secondary_crate_drift() {
    // Regression shape for the drift this contract once missed: the
    // acacia-rendering2d package activates dep:acacia-tilemap, and the
    // tilemap crate unconditionally linked acacia-physics2d even though
    // physics2d is outside render2d's requires closure.
    let package_ids = catalog()
        .iter()
        .map(|spec| spec.id)
        .collect::<BTreeSet<_>>();
    assert!(package_ids.contains("acacia-physics2d"));

    let pre_fix_tilemap = CargoManifestInfo {
        features: BTreeMap::new(),
        dependencies: BTreeMap::from([(
            "acacia-physics2d".to_string(),
            CargoDependencyInfo {
                optional: false,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        )]),
        build_dependencies: BTreeMap::new(),
    };
    let activated = activated_engine_dependencies(
        &pre_fix_tilemap,
        &package_ids,
        CrateActivation::Full {
            default_features: true,
        },
    );
    assert!(
        activated.contains("acacia-physics2d"),
        "an unconditional engine dependency of an activated crate must be attributed"
    );
    let mut render2d_allowed = package_dependency_closure("acacia-rendering2d");
    render2d_allowed.insert("acacia-rendering2d");
    assert!(
        !render2d_allowed.contains("acacia-physics2d"),
        "render2d's requires closure must not absorb physics2d, or the drift is unobservable"
    );

    // The fixed shape: the dependency is optional behind a feature, so a
    // full activation attributes nothing, while the physics2d package's
    // weak acacia-tilemap?/physics-2d forward attributes exactly the
    // physics2d crate — which its own closure allows.
    let fixed_tilemap = CargoManifestInfo {
        features: BTreeMap::from([(
            "physics-2d".to_string(),
            vec!["dep:acacia-physics2d".to_string()],
        )]),
        dependencies: BTreeMap::from([(
            "acacia-physics2d".to_string(),
            CargoDependencyInfo {
                optional: true,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        )]),
        build_dependencies: BTreeMap::new(),
    };
    assert!(
        activated_engine_dependencies(
            &fixed_tilemap,
            &package_ids,
            CrateActivation::Full {
                default_features: true,
            },
        )
        .is_empty()
    );
    let forwarded = activated_engine_dependencies(
        &fixed_tilemap,
        &package_ids,
        CrateActivation::Feature("physics-2d"),
    );
    assert_eq!(
        forwarded.into_iter().collect::<Vec<_>>(),
        vec!["acacia-physics2d".to_string()]
    );

    // The vfx shape: the gated feature sits in the crate's own default
    // set, so the default closure would attribute it — but every
    // engine-package consumer declares the dependency with
    // default-features = false, and the contract must honor that.
    let default_gated_vfx = CargoManifestInfo {
        features: BTreeMap::from([
            ("default".to_string(), vec!["physics-2d".to_string()]),
            (
                "physics-2d".to_string(),
                vec!["dep:acacia-physics2d".to_string()],
            ),
        ]),
        dependencies: BTreeMap::from([(
            "acacia-physics2d".to_string(),
            CargoDependencyInfo {
                optional: true,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        )]),
        build_dependencies: BTreeMap::new(),
    };
    assert!(
        activated_engine_dependencies(
            &default_gated_vfx,
            &package_ids,
            CrateActivation::Full {
                default_features: true,
            },
        )
        .contains("acacia-physics2d")
    );
    assert!(
        activated_engine_dependencies(
            &default_gated_vfx,
            &package_ids,
            CrateActivation::Full {
                default_features: false,
            },
        )
        .is_empty()
    );
}

#[test]
fn activated_engine_dependencies_attributes_weak_forward_to_owned_crate() {
    // Regression shape for the gap the activation walk used to miss
    // entirely: acacia-vfx's real `physics-3d` feature is
    // `["dep:acacia-physics3d"]`, and the acacia-physics3d crate is owned
    // solely by the acacia-physics3d package. Its crate name also
    // coincides with the acacia-physics3d package id, so the walk can
    // attribute it through either the package-id branch or the owned-crate
    // branch. Before the fix, an attribution to an owned crate could
    // silently vanish and a catalog edit could attach the forward under an
    // unrelated package without ever being checked.
    let package_ids = catalog()
        .iter()
        .map(|spec| spec.id)
        .collect::<BTreeSet<_>>();
    let owners = crate_ownership_map();
    assert!(package_ids.contains("acacia-physics3d"));
    assert_eq!(
        owners.get("acacia-physics3d").map(Vec::as_slice),
        Some(["acacia-physics3d"].as_slice()),
        "the acacia-physics3d crate is owned solely by the acacia-physics3d package"
    );

    let vfx_manifest = CargoManifestInfo {
        features: BTreeMap::from([(
            "physics-3d".to_string(),
            vec!["dep:acacia-physics3d".to_string()],
        )]),
        dependencies: BTreeMap::from([(
            "acacia-physics3d".to_string(),
            CargoDependencyInfo {
                optional: true,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        )]),
        build_dependencies: BTreeMap::new(),
    };
    let activated = activated_engine_dependencies(
        &vfx_manifest,
        &package_ids,
        CrateActivation::Feature("physics-3d"),
    );
    assert_eq!(
        activated.into_iter().collect::<Vec<_>>(),
        vec!["acacia-physics3d".to_string()],
        "a forward to an owned crate must attribute the crate, not vanish"
    );

    // (a) Declared under a package whose closure reaches an owner of the
    // acacia-physics3d crate (the acacia-physics3d package owns it
    // directly) must pass.
    let mut physics3d_allowed = package_dependency_closure("acacia-physics3d");
    physics3d_allowed.insert("acacia-physics3d");
    assert!(
        engine_dependency_reachable("acacia-physics3d", &physics3d_allowed, &owners),
        "the acacia-physics3d package owns the acacia-physics3d crate directly, so the forward is reachable"
    );

    // (b) Declared under a package whose closure does not reach the sole
    // owner (acacia-physics3d) must be flagged.
    let mut audio_allowed = package_dependency_closure("acacia-audio");
    audio_allowed.insert("acacia-audio");
    assert!(
        !engine_dependency_reachable("acacia-physics3d", &audio_allowed, &owners),
        "acacia-audio's closure does not reach the owner of the acacia-physics3d crate"
    );
}

#[test]
fn activated_engine_dependencies_attributes_dep_entry_to_owned_non_package_crate() {
    // Same owned-crate resolution as the weak-forward case above, but
    // exercised through a bare `dep:` entry rather than a `crate?/feature`
    // forward, proving attribution is not limited to weak forwards.
    // acacia-mesh is owned by both acacia-rendering and acacia-rendering3d —
    // again never equal to a single package id.
    let package_ids = catalog()
        .iter()
        .map(|spec| spec.id)
        .collect::<BTreeSet<_>>();
    assert!(!package_ids.contains("acacia-mesh"));

    let manifest = CargoManifestInfo {
        features: BTreeMap::from([("default".to_string(), vec!["dep:acacia-mesh".to_string()])]),
        dependencies: BTreeMap::from([(
            "acacia-mesh".to_string(),
            CargoDependencyInfo {
                optional: true,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        )]),
        build_dependencies: BTreeMap::new(),
    };
    let activated = activated_engine_dependencies(
        &manifest,
        &package_ids,
        CrateActivation::Full {
            default_features: true,
        },
    );
    assert_eq!(
        activated.into_iter().collect::<Vec<_>>(),
        vec!["acacia-mesh".to_string()],
        "a dep: entry to an owned non-package crate must be attributed"
    );

    let owners = crate_ownership_map();
    let mut render3d_allowed = package_dependency_closure("acacia-rendering3d");
    render3d_allowed.insert("acacia-rendering3d");
    assert!(
        engine_dependency_reachable("acacia-mesh", &render3d_allowed, &owners),
        "acacia-rendering3d owns acacia-mesh directly, so the dep: entry is reachable"
    );

    let mut navigation2d_allowed = package_dependency_closure("acacia-navigation2d");
    navigation2d_allowed.insert("acacia-navigation2d");
    assert!(
        !engine_dependency_reachable("acacia-mesh", &navigation2d_allowed, &owners),
        "acacia-navigation2d's closure reaches neither owner of acacia-mesh"
    );
}

#[test]
fn crate_ownership_closure_allows_edges_within_reach() {
    // acacia-rendering3d requires acacia-rendering, so a crate owned by
    // render3d may unconditionally depend on a crate owned by render,
    // on an unowned crate, and (weakly) on a crate owned by an
    // unrelated package.
    let owners = BTreeMap::from([
        ("acacia-fake-leaf", vec!["acacia-rendering3d"]),
        ("acacia-fake-base", vec!["acacia-rendering"]),
    ]);
    let dependencies = BTreeMap::from([
        (
            "acacia-fake-base".to_string(),
            CargoDependencyInfo {
                optional: false,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        ),
        (
            "acacia-fake-unowned".to_string(),
            CargoDependencyInfo {
                optional: false,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        ),
        (
            "acacia-audio".to_string(),
            CargoDependencyInfo {
                optional: true,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
        ),
    ]);

    let mismatches = crate_ownership_mismatches(
        "acacia-fake-leaf",
        &["acacia-rendering3d"],
        &dependencies,
        &owners,
    );

    assert!(
        mismatches.is_empty(),
        "expected no mismatches: {mismatches:?}"
    );
}

#[test]
fn crate_ownership_closure_flags_unconditional_edges_outside_reach() {
    // acacia-audio requires only acacia-core, so it never reaches
    // render3d: an unconditional dependency from a render3d-owned crate
    // onto an audio-owned crate must be flagged.
    let owners = BTreeMap::from([
        ("acacia-fake-leaf", vec!["acacia-rendering3d"]),
        ("acacia-fake-unreachable", vec!["acacia-audio"]),
    ]);
    let dependencies = BTreeMap::from([(
        "acacia-fake-unreachable".to_string(),
        CargoDependencyInfo {
            optional: false,
            default_features: true,
            path: None,
            features: Vec::new(),
        },
    )]);

    let mismatches = crate_ownership_mismatches(
        "acacia-fake-leaf",
        &["acacia-rendering3d"],
        &dependencies,
        &owners,
    );

    assert_eq!(
        mismatches.len(),
        1,
        "expected exactly one mismatch: {mismatches:?}"
    );
    assert!(mismatches[0].contains("acacia-fake-unreachable"));
}

#[test]
fn crate_ownership_closure_allows_shared_crate_via_any_co_owner() {
    // A crate co-owned by two packages (an ALLOWED_SHARED_CRATES entry)
    // satisfies closure through whichever co-owner the dependent's
    // owner can reach, even if the other co-owner is unrelated.
    let owners = BTreeMap::from([
        ("acacia-fake-leaf", vec!["acacia-rendering2d"]),
        (
            "acacia-fake-shared",
            vec!["acacia-audio", "acacia-rendering2d"],
        ),
    ]);
    let dependencies = BTreeMap::from([(
        "acacia-fake-shared".to_string(),
        CargoDependencyInfo {
            optional: false,
            default_features: true,
            path: None,
            features: Vec::new(),
        },
    )]);

    let mismatches = crate_ownership_mismatches(
        "acacia-fake-leaf",
        &["acacia-rendering2d"],
        &dependencies,
        &owners,
    );

    assert!(
        mismatches.is_empty(),
        "shared-crate co-ownership should satisfy closure: {mismatches:?}"
    );
}

#[test]
fn ui_package_uses_window_not_strong_render2d_boundary() {
    let ui = package_spec("acacia-ui").unwrap();
    assert_eq!(ui.requires, ["acacia-input", "acacia-window"]);
    let resolved = crate::resolve_engine_packages(["acacia-ui"]).unwrap();
    assert!(resolved.contains("acacia-input"));
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-window"));
    assert!(
        !ui.requires.contains(&"acacia-rendering2d"),
        "UI should not require the 2D renderer package"
    );

    for (context, entries) in [
        ("runtime", ui.runtime_feature_entries),
        ("scripting-ffi", ui.scripting_ffi_feature_entries),
        ("editor-runtime", ui.editor_runtime_feature_entries),
        ("editor-app", ui.editor_app_feature_entries),
    ] {
        for entry in entries {
            assert!(
                *entry != "dep:acacia-render2d"
                    && *entry != "acacia-rendering2d"
                    && !entry.starts_with("acacia-render2d/"),
                "UI {context} entries must not strongly enable render2d: {entry}"
            );
        }
    }
}

#[test]
fn editor_build_plan_resolves_catalog_package_selection() {
    let root = workspace_root();
    let plan = resolve_editor_build_plan(&editor_build_profile_root(&root), "acacia-ui").unwrap();

    assert_eq!(plan.source, "custom");
    assert_eq!(plan.mode, "custom");
    assert!(plan.packages.contains("acacia-ui"));
    assert!(plan.packages.contains("acacia-rendering"));
    assert!(!plan.packages.contains("acacia-rendering2d"));
    assert!(
        plan.manifest
            .managed_defines
            .contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI")
    );
}

include!("tests_facade.rs");
include!("tests_edge_purity.rs");
include!("tests_writer.rs");

use super::*;

#[test]
fn app_viewport_types_flow_through_viewport_contract() {
    let main_src = include_str!("../../main.rs");
    let contract_src = include_str!("../../viewport_contract.rs");

    assert!(
        main_src
            .contains("#[cfg(feature = \"editor-package-acacia-editor\")]\nmod viewport_contract;"),
        "editor shell must expose a single viewport contract facade to app modules"
    );
    assert!(
        contract_src.contains("pub struct TransformValues")
            && contract_src.contains("pub struct ViewportDebugStats")
            && contract_src.contains("pub enum ViewportViewMode")
            && contract_src.contains("ViewportRenderer")
            && contract_src.contains("pub use crate::viewport::ViewportRenderer;")
            && contract_src
                .contains("pub use crate::viewport_base::{GizmoTool, ViewportRenderer};")
            && contract_src.contains("pub use acacia_gizmos::GizmoTool;"),
        "viewport contract must own shared viewport types and select the renderer implementation"
    );

    for (name, src) in [
        ("action_registry.rs", include_str!("../action_registry.rs")),
        ("app_state.rs", include_str!("../app_state.rs")),
        ("asset_actions.rs", include_str!("../asset_actions.rs")),
        ("build_jobs.rs", include_str!("../build_jobs.rs")),
        ("console_actions.rs", include_str!("../console_actions.rs")),
        ("live_server.rs", include_str!("../live_server.rs")),
        ("play_actions.rs", include_str!("../play_actions.rs")),
        ("play_runtime.rs", include_str!("../play_runtime.rs")),
        (
            "profiler_actions.rs",
            include_str!("../profiler_actions.rs"),
        ),
        ("render_timer.rs", include_str!("../render_timer.rs")),
        ("script_build.rs", include_str!("../script_build.rs")),
        ("smoke_mode.rs", include_str!("../smoke_mode.rs")),
        ("viewport_input.rs", include_str!("../viewport_input.rs")),
        (
            "viewport_preview.rs",
            include_str!("../viewport_preview.rs"),
        ),
        (
            "viewport_startup.rs",
            include_str!("../viewport_startup.rs"),
        ),
        (
            "viewport_surfaces.rs",
            include_str!("../viewport_surfaces.rs"),
        ),
    ] {
        assert!(
            !src.contains("use crate::viewport::")
                && !src.contains("use crate::viewport_base::")
                && !src.contains("use acacia_gizmos::GizmoTool"),
            "{name} must import viewport types through viewport_contract"
        );
    }
}

#[test]
fn asset_actions_are_split_by_domain() {
    let coordinator_src = include_str!("../asset_actions.rs");
    let browser_src = include_str!("../asset_actions/browser.rs");
    let edit_src = include_str!("../asset_actions/edit.rs");
    let world_src = include_str!("../asset_actions/world.rs");

    for delegate in [
        "browser::wire_asset_browser_actions(window, host, project_root);",
        "edit::wire_asset_edit_actions(window, host, project_root);",
        "world::wire_asset_world_actions(window, host, renderer);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "asset action coordinator must delegate `{delegate}`"
        );
    }

    for callback in [
        "on_select_asset",
        "on_open_reference_asset",
        "on_select_project_settings",
        "on_select_folder",
        "on_import_asset",
        "on_reimport_asset",
        "on_reimport_stale_assets",
        "on_refresh_assets",
        "on_asset_filter_changed",
    ] {
        assert!(
            browser_src.contains(callback),
            "asset browser module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "asset action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_rename_asset",
        "on_set_asset_labels",
        "on_move_asset",
        "on_delete_asset",
        "on_open_asset",
        "on_reveal_asset",
    ] {
        assert!(
            edit_src.contains(callback),
            "asset edit module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "asset action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_instantiate_node_asset",
        "on_drop_asset_onto_node",
        "on_drop_asset_onto_viewport",
    ] {
        assert!(
            world_src.contains(callback),
            "asset world module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "asset action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn editor_package_manifest_reports_direct_launch_missing_packages() {
    let temp = tempfile::tempdir().unwrap();
    write_package_test_project(temp.path(), &["acacia-render3d"]);
    let core = acacia_engine_packages::resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
    let manifest = acacia_engine_packages::EditorPackageBuildManifest::new("core", &core);

    let missing = missing_editor_packages_for_project(&manifest, temp.path()).unwrap();

    assert_eq!(
        missing,
        vec!["acacia-render".to_string(), "acacia-render3d".to_string()]
    );
}

#[test]
fn viewport_view_mode_switch_is_owned_by_shared_rendering() {
    let source = include_str!("../../../ui/panels/viewport.slint");
    let view_group = source
        .find("view-group := HorizontalLayout")
        .expect("viewport view mode group must exist");
    let group_source = &source[view_group..];

    assert!(
        source.contains("if EditorBridge.can-use-render-view-mode: Rectangle")
            && source.contains("EditorBridge.set-viewport-view-mode(0)")
            && source.contains("EditorBridge.set-viewport-view-mode(1)"),
        "the 2D/3D viewport view switch must be owned by shared acacia-render"
    );
    assert!(
        !group_source.contains("can-create-world-2d")
            && !group_source.contains("can-create-world-3d")
            && !group_source.contains("render2d")
            && !group_source.contains("render3d"),
        "viewport view-mode buttons must not be gated by render2d/render3d world creation"
    );
}

#[test]
fn unique_asset_stem_skips_taken_stems_ignoring_extension_and_case() {
    let assets = [
        asset_at("assets/materials/Material.acaciadata"),
        asset_at("assets/materials/material2.acaciadata"),
        asset_at("assets/meshes/Material.mesh"),
    ];
    // Material + Material2 are taken under materials/ (case-insensitively);
    // the meshes/ entry does not count. Mesh extension is ignored.
    assert_eq!(
        unique_asset_stem(&assets, "materials", "Material"),
        "Material3"
    );
}

#[test]
fn unique_asset_stem_ignores_assets_in_nested_subfolders() {
    let assets = [asset_at("assets/meshes/sub/Cube.mesh")];
    // The nested asset is not an immediate child of meshes/, so Cube is free.
    assert_eq!(unique_asset_stem(&assets, "meshes", "Cube"), "Cube");
}

#[test]
fn node_asset_stem_keeps_a_plain_node_name() {
    assert_eq!(node_asset_stem("Player"), "Player");
    // Inner spaces are preserved; only the surrounding whitespace is trimmed.
    assert_eq!(node_asset_stem("  Enemy Spawner  "), "Enemy Spawner");
}

#[test]
fn node_asset_stem_strips_path_and_extension_separators() {
    // The writer treats `/`, `\\`, and `.` as path/extension separators, so they
    // are dropped from the default stem.
    assert_eq!(node_asset_stem("a/b\\c.d"), "abcd");
    assert_eq!(node_asset_stem("Level.01"), "Level01");
}

#[test]
fn node_asset_stem_falls_back_when_nothing_usable_remains() {
    assert_eq!(node_asset_stem(""), "NodeAsset");
    assert_eq!(node_asset_stem("   "), "NodeAsset");
    // A name made entirely of stripped separators also falls back.
    assert_eq!(node_asset_stem("..//\\"), "NodeAsset");
}

#[test]
fn parse_labels_trims_and_drops_empties() {
    assert_eq!(
        parse_labels(" hero ,  enemy,prop "),
        vec!["hero".to_string(), "enemy".to_string(), "prop".to_string()]
    );
    // Trailing/leading commas and whitespace-only entries never yield a blank
    // label; an all-empty input collapses to no labels (clears them).
    assert_eq!(
        parse_labels("a,,b, ,"),
        vec!["a".to_string(), "b".to_string()]
    );
    assert!(parse_labels("").is_empty());
    assert!(parse_labels("   ,  , ").is_empty());
}

#[test]
fn unique_folder_name_skips_existing_sibling_folders() {
    let assets = [
        asset_at("assets/NewFolder/a.txt"),
        asset_at("assets/NewFolder2/b.txt"),
    ];
    assert_eq!(unique_folder_name(&assets, "", "NewFolder"), "NewFolder3");
}

#[test]
fn unique_folder_name_scopes_to_parent_folder() {
    let assets = [
        asset_at("assets/textures/NewFolder/a.txt"),
        asset_at("assets/other/NewFolder/b.txt"),
    ];
    // Only textures/NewFolder counts under parent "textures"; the root-level
    // sibling NewFolder is free again under a different parent.
    assert_eq!(
        unique_folder_name(&assets, "textures", "NewFolder"),
        "NewFolder2"
    );
    assert_eq!(unique_folder_name(&assets, "", "NewFolder"), "NewFolder");
}

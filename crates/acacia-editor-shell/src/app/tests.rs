use super::inspector_helpers::{
    array_path_from_field_key, component_array_op_from, inspector_row_stamp, layer_mask_bit_set,
    reparent_mark_status,
};
use super::play_session::{
    play_chrome_state, play_cleanup_failure, play_failure_state, play_session_state_label,
    PlayChromeState,
};
use super::selection_helpers::{
    active_after_selection, compute_selection, viewport_selection_toggle,
};
use super::{
    append_toast, build_target_for_project, default_new_project_template_id,
    editor_package_capabilities_for_project, editor_surface_can_poll_pending_readback,
    editor_surface_should_render, enabled_build_targets_for_project, encode_png, game_view_profile,
    game_view_profile_labels, game_view_render_metrics, game_view_render_metrics_with_fallback,
    host_target_index, host_target_token, managed_menu_entries,
    missing_editor_packages_for_project, node_asset_stem, node_create_menu_entries,
    note_settings_apply_on_next_play, panel_point_to_buffer_px, parse_labels, parse_live_route,
    play_can_step_one_state, play_key_name, play_should_step_state, play_text_input,
    project_path_matches_current, project_relative_path, project_settings_categories, remove_toast,
    render_authoring_capabilities_for_project, save_world_as_filename_seed, template_preset_rows,
    unique_asset_stem, unique_folder_name, viewport_should_consume_play_snapshot,
    world_open_argument, AssetEntry, EditorCommandResult, EditorPackageCapabilities, EditorService,
    LiveRoute, LiveSurface, PlayAction, PlaySessionState, RenderBufferMetrics, ToastKind,
    ViewportSurfaceMetrics,
};
#[cfg(feature = "editor-package-acacia-ui")]
use super::{ui_document_preview_world, UiDocumentPreviewMode};
use crate::managed_editor::{
    AssetActionDeclaration, AssetImporterDeclaration, AssetPreviewProviderDeclaration,
    CommandDeclaration, ComponentTypeDeclaration, EditorOverlayDeclaration, EditorToolDeclaration,
    EditorWindowDeclaration, InspectorEditorDeclaration, ManagedEditorDeclarations,
    ManagedTypeDeclaration, MenuItemDeclaration, NodeCreationDeclaration, ShortcutDeclaration,
};
use acacia_editor::service::{EditorCommandErrorKind, EditorRefreshHint};
use acacia_editor::state::{ComponentArrayOp, NewNodeParent, NodeDimension};
use slint::Model;
use std::path::{Path, PathBuf};

#[path = "tests/build_targets.rs"]
mod build_targets;

fn asset_at(path: &str) -> AssetEntry {
    AssetEntry::new(format!("id-{path}"), "name", "TextAsset", path)
}

fn write_package_test_project(project: &Path, packages: &[&str]) {
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            r#"[project]
name = "package-test"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [{enabled}]
"#
        ),
    )
    .unwrap();
}

#[test]
fn vendored_heroicons_have_visible_svg_paint_fallbacks() {
    let icons_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/icons");
    let mut checked = 0usize;
    for entry in std::fs::read_dir(&icons_dir).expect("ui/icons must be readable") {
        let path = entry.expect("icon entry must be readable").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
            continue;
        }
        checked += 1;
        let source = std::fs::read_to_string(&path).expect("icon SVG must be readable");
        assert!(
                !source.contains("currentColor"),
                "{} must use explicit SVG paint so icons remain visible when Slint does not resolve CSS currentColor",
                path.display()
            );
        assert!(
            source.contains("fill=\"#ffffff\""),
            "{} must have a visible SVG fill fallback",
            path.display()
        );
        for line in source.lines().filter(|line| line.contains("<path")) {
            assert!(
                line.contains("fill=\"#ffffff\"") || line.contains("stroke=\"#ffffff\""),
                "{} has an unpainted SVG path: {line}",
                path.display()
            );
        }
    }
    assert!(checked > 0, "ui/icons must contain vendored Heroicon SVGs");

    let ui_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let icon_component =
        std::fs::read_to_string(ui_dir.join("icons.slint")).expect("icons.slint must be readable");
    let mut png_references = 0usize;
    for line in icon_component
        .lines()
        .filter(|line| line.contains("@image-url(\"icons"))
    {
        let marker = "@image-url(\"";
        let start = line.find(marker).expect("image-url marker must exist") + marker.len();
        let end = line[start..]
            .find('"')
            .expect("image-url path must be terminated")
            + start;
        let reference = &line[start..end];
        png_references += 1;
        assert!(
            reference.starts_with("icons-png/") && reference.ends_with(".png"),
            "Slint icon runtime references must use rasterized PNG Heroicons, got {reference}"
        );
        assert!(
            ui_dir.join(reference).exists(),
            "Slint icon runtime reference is missing: {reference}"
        );
        let png =
            std::fs::read(ui_dir.join(reference)).expect("Slint icon runtime PNG must be readable");
        assert!(
            png.len() > 26 && &png[0..8] == b"\x89PNG\r\n\x1a\n",
            "Slint icon runtime reference must be a PNG: {reference}"
        );
        assert_eq!(
            png[25], 6,
            "Slint icon runtime PNGs must be RGBA color type 6: {reference}"
        );
    }
    assert!(
        png_references > 0,
        "icons.slint must register rasterized Heroicon PNGs"
    );
    assert!(
        !icon_component.contains("colorize:"),
        "Heroicon PNGs must render directly; Image.colorize produced blank native-shell glyphs"
    );
    assert!(
            icon_component.contains("export component Icon inherits Rectangle"),
            "Icon must wrap Image in a Rectangle so caller-provided source is not clobbered by inherited Image state"
        );
    assert!(
        !icon_component.contains("export component Icon inherits Image"),
        "Icon must not inherit Image; that path produced blank native-shell glyphs"
    );
}

#[test]
fn managed_menu_entries_are_built_from_valid_command_declarations() {
    let declarations = ManagedEditorDeclarations {
        windows: Vec::<EditorWindowDeclaration>::new(),
        commands: vec![CommandDeclaration {
            id: "acacia.tests.command".to_string(),
            display_name: "Plugin Command".to_string(),
            category: "Tests".to_string(),
            description: "Runs a plugin command.".to_string(),
        }],
        menu_items: vec![
            MenuItemDeclaration {
                path: "Tests/Plugin Command".to_string(),
                command_id: "acacia.tests.command".to_string(),
                order: 20,
            },
            MenuItemDeclaration {
                path: "Tests/Missing".to_string(),
                command_id: "acacia.tests.missing".to_string(),
                order: 10,
            },
        ],
        shortcuts: Vec::<ShortcutDeclaration>::new(),
        node_creations: Vec::<NodeCreationDeclaration>::new(),
        tools: Vec::<EditorToolDeclaration>::new(),
        asset_actions: Vec::<AssetActionDeclaration>::new(),
        asset_preview_providers: Vec::<AssetPreviewProviderDeclaration>::new(),
        asset_importers: Vec::<AssetImporterDeclaration>::new(),
        asset_postprocessors: Vec::<ManagedTypeDeclaration>::new(),
        overlays: Vec::<EditorOverlayDeclaration>::new(),
        inspector_editors: Vec::<InspectorEditorDeclaration>::new(),
        build_processors: Vec::<ManagedTypeDeclaration>::new(),
        loaded_plugin_assemblies: Vec::new(),
    };

    let rows = managed_menu_entries(&declarations);

    assert_eq!(rows.row_count(), 1);
    let row = rows.row_data(0).expect("managed menu row");
    assert_eq!(row.title.as_str(), "Tests/Plugin Command");
    assert_eq!(row.command_id.as_str(), "acacia.tests.command");
}

#[test]
fn node_create_menu_entries_are_filtered_by_enabled_packages() {
    let declarations = ManagedEditorDeclarations {
        windows: Vec::<EditorWindowDeclaration>::new(),
        commands: Vec::<CommandDeclaration>::new(),
        menu_items: Vec::<MenuItemDeclaration>::new(),
        shortcuts: Vec::<ShortcutDeclaration>::new(),
        node_creations: vec![
            NodeCreationDeclaration {
                id: "acacia.create.general".to_string(),
                menu_path: "Create/General Node".to_string(),
                display_name: "General Node".to_string(),
                dimension: "general".to_string(),
                components: Vec::new(),
                icon_id: "square-3-stack-3d".to_string(),
                order: 0,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.node2d".to_string(),
                menu_path: "Create/Node2D".to_string(),
                display_name: "Node2D".to_string(),
                dimension: "2d".to_string(),
                components: Vec::new(),
                icon_id: "rectangle-group".to_string(),
                order: 5,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.node3d".to_string(),
                menu_path: "Create/Node3D".to_string(),
                display_name: "Node3D".to_string(),
                dimension: "3d".to_string(),
                components: Vec::new(),
                icon_id: "cube".to_string(),
                order: 6,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.camera2d".to_string(),
                menu_path: "Create/Camera2D".to_string(),
                display_name: "Camera2D".to_string(),
                dimension: "2d".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "Camera2D".to_string(),
                    display_name: "Camera2D".to_string(),
                }],
                icon_id: "camera".to_string(),
                order: 10,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.camera3d".to_string(),
                menu_path: "Create/Camera3D".to_string(),
                display_name: "Camera3D".to_string(),
                dimension: "3d".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "Camera3D".to_string(),
                    display_name: "Camera3D".to_string(),
                }],
                icon_id: "camera".to_string(),
                order: 20,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.ui.panel".to_string(),
                menu_path: "Create/UI/Panel".to_string(),
                display_name: "Panel".to_string(),
                dimension: "general".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "UICanvas".to_string(),
                    display_name: "UICanvas".to_string(),
                }],
                icon_id: "rectangle-group".to_string(),
                order: 30,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.ui.button".to_string(),
                menu_path: "Create/UI/Button".to_string(),
                display_name: "Button".to_string(),
                dimension: "general".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "UICanvas".to_string(),
                    display_name: "UICanvas".to_string(),
                }],
                icon_id: "rectangle-group".to_string(),
                order: 40,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.ui.label".to_string(),
                menu_path: "Create/UI/Label".to_string(),
                display_name: "Label".to_string(),
                dimension: "general".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "UICanvas".to_string(),
                    display_name: "UICanvas".to_string(),
                }],
                icon_id: "document-text".to_string(),
                order: 50,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.ui.image".to_string(),
                menu_path: "Create/UI/Image".to_string(),
                display_name: "Image".to_string(),
                dimension: "general".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "UICanvas".to_string(),
                    display_name: "UICanvas".to_string(),
                }],
                icon_id: "photo".to_string(),
                order: 60,
                placement: "none".to_string(),
            },
        ],
        tools: Vec::<EditorToolDeclaration>::new(),
        asset_actions: Vec::<AssetActionDeclaration>::new(),
        asset_preview_providers: Vec::<AssetPreviewProviderDeclaration>::new(),
        asset_importers: Vec::<AssetImporterDeclaration>::new(),
        asset_postprocessors: Vec::<ManagedTypeDeclaration>::new(),
        overlays: Vec::<EditorOverlayDeclaration>::new(),
        inspector_editors: Vec::<InspectorEditorDeclaration>::new(),
        build_processors: Vec::<ManagedTypeDeclaration>::new(),
        loaded_plugin_assemblies: Vec::new(),
    };
    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-render2d", "acacia-ui"]).unwrap();
    let manifest = acacia_editor_manifest::build_builtin_manifest_for_packages(&packages);

    let rows = node_create_menu_entries(&declarations, &manifest);
    let titles = (0..rows.row_count())
        .map(|index| rows.row_data(index).unwrap().title.to_string())
        .collect::<Vec<_>>();

    assert_eq!(
        titles,
        vec![
            "General Node",
            "Node2D",
            "Camera2D",
            "UI/Panel",
            "UI/Button",
            "UI/Label",
            "UI/Image"
        ]
    );
    assert!(!titles.iter().any(|title| title == "Node3D"));
    assert!(!titles.iter().any(|title| title == "Camera3D"));
}

#[test]
fn unique_asset_stem_uses_base_when_folder_is_empty() {
    assert_eq!(unique_asset_stem(&[], "materials", "Material"), "Material");
}

#[test]
fn layer_mask_bit_set_decodes_each_bit_u32_safe() {
    // Low bits decode straightforwardly.
    assert!(layer_mask_bit_set("5", 0));
    assert!(!layer_mask_bit_set("5", 1));
    assert!(layer_mask_bit_set("5", 2));
    // The high bit (bit 31) overflows `i32`; the decode stays in `u32` so it
    // round-trips. `2147483648` == 1 << 31.
    assert!(layer_mask_bit_set("2147483648", 31));
    assert!(!layer_mask_bit_set("2147483648", 30));
    // u32::MAX has every bit set.
    assert!(layer_mask_bit_set("4294967295", 0));
    assert!(layer_mask_bit_set("4294967295", 31));
    // Out-of-range bits and malformed masks read as clear.
    assert!(!layer_mask_bit_set("5", 32));
    assert!(!layer_mask_bit_set("5", -1));
    assert!(!layer_mask_bit_set("not-a-number", 0));
}

#[test]
fn platform_build_package_alone_has_no_targets() {
    let temp = tempfile::tempdir().unwrap();
    write_package_test_project(temp.path(), &["acacia-platform-build"]);

    let targets = enabled_build_targets_for_project(temp.path()).unwrap();
    assert!(targets.is_empty());
    assert!(build_target_for_project(temp.path(), 0).is_err());
}

#[test]
fn build_target_out_of_range_is_explicit_error() {
    let temp = tempfile::tempdir().unwrap();
    write_package_test_project(temp.path(), &["acacia-platform-macos"]);

    assert!(build_target_for_project(temp.path(), 99).is_err());
    assert!(build_target_for_project(temp.path(), -1).is_err());
}

#[test]
fn host_target_index_selects_host_when_enabled() {
    let temp = tempfile::tempdir().unwrap();
    let package = match host_target_token() {
        "windows" => "acacia-platform-windows",
        "macos" => "acacia-platform-macos",
        "linux" => "acacia-platform-linux",
        other => panic!("unexpected host target token {other}"),
    };
    write_package_test_project(temp.path(), &[package]);

    let index = host_target_index(temp.path()).unwrap();
    assert_eq!(
        build_target_for_project(temp.path(), index).unwrap().token,
        host_target_token()
    );
}

#[test]
fn render_authoring_capabilities_follow_render_packages() {
    let temp = tempfile::tempdir().unwrap();
    write_package_test_project(temp.path(), &["acacia-render2d"]);
    assert_eq!(
        render_authoring_capabilities_for_project(temp.path()).unwrap(),
        (true, true, false)
    );

    write_package_test_project(temp.path(), &["acacia-render3d"]);
    assert_eq!(
        render_authoring_capabilities_for_project(temp.path()).unwrap(),
        (true, false, true)
    );

    write_package_test_project(temp.path(), &["acacia-render"]);
    assert_eq!(
        render_authoring_capabilities_for_project(temp.path()).unwrap(),
        (true, false, false)
    );

    write_package_test_project(temp.path(), &["acacia-ui"]);
    assert_eq!(
        render_authoring_capabilities_for_project(temp.path()).unwrap(),
        (true, false, false)
    );
}

fn item_has_presence_condition(source: &str, title: &str, condition: &str) -> bool {
    let marker = format!("title: \"{title}\";");
    let Some(title_pos) = source.find(&marker) else {
        return false;
    };
    let prefix = &source[..title_pos];
    let condition_marker = format!("if {condition}: MenuItem");
    let Some(condition_pos) = prefix.rfind(&condition_marker) else {
        return false;
    };
    title_pos.saturating_sub(condition_pos) < 160
}

#[test]
fn file_new_world_menu_items_are_package_gated_in_every_menu_bar() {
    for source in [
        include_str!("../../ui/main.slint"),
        include_str!("../../ui/dock/region.slint"),
    ] {
        assert!(
            item_has_presence_condition(source, "3D World", "EditorBridge.can-create-world-3d"),
            "3D world creation must be absent without the render3d package"
        );
        assert!(
            item_has_presence_condition(source, "2D World", "EditorBridge.can-create-world-2d"),
            "2D world creation must be absent without the render2d package"
        );
    }
}

/// INVARIANT: "Add Component…" must never set `request-open-component-picker`
/// during a multi-selection. The flag's only consumer/clearer is the
/// Inspector's `ComponentPickerButton`, which only exists for a single
/// selection (`if EditorBridge.inspector-selection-count <= 1`). Gating the
/// menu item on `has-selection` alone let a 2+ node selection set the flag
/// with nobody left to clear it, wedging until a later single-selection
/// unexpectedly auto-opened the picker. Both `enabled` and the `activated`
/// body must carry the same `inspector-selection-count <= 1` check, since a
/// keyboard activation can fire even when `enabled` has drifted stale. This
/// covers both native menu bars AND the hierarchy row context menu, whose
/// preserve-on-right-click rule now lets it sit on a 2+ node target.
#[test]
fn add_component_menu_item_is_single_selection_gated_in_every_menu() {
    let single_selection_gate =
        "EditorBridge.has-selection && EditorBridge.inspector-selection-count <= 1";
    for (label, source) in [
        ("main.slint", include_str!("../../ui/main.slint")),
        (
            "dock/region.slint",
            include_str!("../../ui/dock/region.slint"),
        ),
        (
            "panels/hierarchy.slint",
            include_str!("../../ui/panels/hierarchy.slint"),
        ),
    ] {
        let title_pos = source
            .find("title: \"Add Component…\";")
            .unwrap_or_else(|| panic!("{label}: `Add Component…` MenuItem not found"));
        let after_title = &source[title_pos..];
        let enabled_pos = after_title
            .find("enabled:")
            .unwrap_or_else(|| panic!("{label}: Add Component… has no `enabled` clause"));
        let activated_pos = after_title
            .find("activated => {")
            .unwrap_or_else(|| panic!("{label}: Add Component… has no `activated` handler"));
        assert!(
            enabled_pos < activated_pos,
            "{label}: `enabled` must precede `activated` on Add Component…"
        );
        let enabled_clause = &after_title[enabled_pos..activated_pos];
        assert!(
            enabled_clause.contains(single_selection_gate),
            "{label}: Add Component… must stay disabled during multi-selection, matching \
             the Inspector's ComponentPickerButton (the only consumer/clearer of the flag)"
        );
        let handler_end = after_title[activated_pos..]
            .find("\n            }")
            .unwrap_or_else(|| panic!("{label}: Add Component… activated handler never closes"));
        let handler_body = &after_title[activated_pos..activated_pos + handler_end];
        assert!(
            handler_body.contains(single_selection_gate),
            "{label}: Add Component… activated handler must re-check the single-selection \
             gate itself, since a keyboard activation can bypass a stale `enabled`"
        );
    }
}

#[test]
fn component_picker_button_requires_an_attachable_action() {
    let inspector = include_str!("../../ui/panels/inspector.slint")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let attachable_gate =
        "EditorBridge.component-options.length > 0 || EditorBridge.component-picker-needs-build";
    assert!(
        inspector.contains(&format!(
            "enabled: EditorBridge.has-selection && ({attachable_gate});"
        )),
        "Inspector Add Component button must be disabled when no component or script-build action exists"
    );
    assert!(
        inspector.contains(&format!(
            "root.open-requested && EditorBridge.has-selection && ({attachable_gate})"
        )),
        "request-open-component-picker must not open an empty component picker"
    );
    assert!(
        inspector.contains(&format!("if ({attachable_gate}) {{")),
        "button click handler must re-check the attachable-action gate"
    );
}

#[test]
fn package_owned_asset_and_build_menu_items_are_gated_in_every_menu_bar() {
    for source in [
        include_str!("../../ui/main.slint"),
        include_str!("../../ui/dock/region.slint"),
    ] {
        // Build… is intentionally NOT gated by an `if` presence-condition like
        // the asset-creation items below: it stays in the menu tree, disabled
        // with an inline explanation, so the user can discover it exists even
        // without the platform-build package enabled (finding E5).
        assert!(
            !source.contains("if EditorBridge.can-open-build-window: MenuItem"),
            "Build… must not be removed from the menu tree by an `if` guard; \
             it stays present and disabled instead"
        );
        assert!(
            source.contains("Build… (enable a platform-build package in Project Settings)"),
            "Build… must show an inline explanation when disabled instead of vanishing"
        );
        assert!(
            source.contains(
                "enabled: EditorBridge.can-open-build-window && !EditorBridge.is-building && !EditorBridge.is-playing;"
            ),
            "Build… must still gate its enabled state on can-open-build-window"
        );
        assert!(
            item_has_presence_condition(source, "New Material", "EditorBridge.can-create-material"),
            "material creation must be absent without acacia-render"
        );
        assert!(
            item_has_presence_condition(
                source,
                "New Shader Graph",
                "EditorBridge.can-create-shader-graph"
            ),
            "Shader Graph creation must be absent without acacia-graph"
        );
        assert!(
            item_has_presence_condition(
                source,
                "New Animation Clip",
                "EditorBridge.can-create-animation-clip"
            ),
            "animation clip creation must be absent without acacia-animation"
        );
        assert!(
            item_has_presence_condition(source, "New Timeline", "EditorBridge.can-create-timeline"),
            "timeline creation must be absent without acacia-timeline"
        );
        assert!(
            item_has_presence_condition(
                source,
                "New UI Document",
                "EditorBridge.can-create-ui-document"
            ),
            "UI document creation must be absent without acacia-ui"
        );
        assert!(
            item_has_presence_condition(
                source,
                "New Cube",
                "EditorBridge.can-create-primitive-mesh"
            ),
            "primitive mesh creation must be absent without acacia-render3d"
        );
    }
    let asset_actions_src = include_str!("asset_actions.rs");
    let asset_create_actions_src = include_str!("asset_create_actions.rs");
    let asset_create_core_src = include_str!("asset_create_actions/core.rs");
    let asset_create_packages_src = include_str!("asset_create_actions/packages.rs");
    assert!(
        asset_actions_src.contains("wire_asset_create_actions(window, host);"),
        "generic asset actions must delegate create-menu wiring to asset_create_actions"
    );
    assert!(
        asset_create_actions_src.contains("core::wire_core_asset_create_actions(window, host);")
            && asset_create_actions_src
                .contains("packages::wire_package_asset_create_actions(window, host);"),
        "asset create coordinator must delegate core and package create callbacks"
    );
    for callback in [
        "on_create_folder",
        "on_create_data_asset",
        "on_create_script",
    ] {
        assert!(
            asset_create_core_src.contains(callback),
            "core asset create module must own `{callback}`"
        );
        assert!(
            !asset_create_actions_src.contains(callback),
            "asset create coordinator must not own `{callback}`"
        );
    }
    let floating_forwarders_src = include_str!("floating_forwarders.rs");
    for (feature, callback) in [
        ("editor-package-acacia-render", "on_create_material"),
        ("editor-package-acacia-graph", "on_create_shader_graph"),
        ("editor-package-acacia-render3d", "on_create_primitive_mesh"),
        ("editor-package-acacia-ui", "on_create_ui_document"),
    ] {
        assert!(
            !asset_actions_src.contains(callback),
            "generic asset actions must not own package-specific create callback `{callback}`"
        );
        assert!(
            !asset_create_actions_src.contains(callback),
            "asset create coordinator must not own package-specific create callback `{callback}`"
        );
        let asset_callback_index = asset_create_packages_src
            .find(callback)
            .unwrap_or_else(|| panic!("asset create actions must mention `{callback}`"));
        let asset_prefix_start = asset_callback_index.saturating_sub(90);
        assert!(
            asset_create_packages_src[asset_prefix_start..asset_callback_index]
                .contains(&format!("#[cfg(feature = \"{feature}\")]")),
            "asset create action `{callback}` must be gated by `{feature}`"
        );
        let forwarder_callback_index = floating_forwarders_src
            .find(callback)
            .unwrap_or_else(|| panic!("floating forwarders must mention `{callback}`"));
        let forwarder_prefix_start = forwarder_callback_index.saturating_sub(90);
        assert!(
            floating_forwarders_src[forwarder_prefix_start..forwarder_callback_index]
                .contains(&format!("#[cfg(feature = \"{feature}\")]")),
            "floating forwarder `{callback}` must be gated by `{feature}`"
        );
    }
}

#[test]
fn package_capability_sync_sets_asset_creation_flags() {
    let temp = tempfile::tempdir().unwrap();
    write_package_test_project(
        temp.path(),
        &["acacia-render2d", "acacia-ui", "acacia-graph"],
    );

    let capabilities = editor_package_capabilities_for_project(temp.path());

    assert_eq!(
        capabilities,
        EditorPackageCapabilities {
            can_open_build_window: false,
            can_create_material: true,
            can_create_shader_graph: true,
            can_create_animation_clip: false,
            can_create_timeline: false,
            can_create_ui_document: true,
            can_create_primitive_mesh: false,
        }
    );

    write_package_test_project(
        temp.path(),
        &[
            "acacia-timeline",
            "acacia-platform-build",
            "acacia-render3d",
        ],
    );
    let capabilities = editor_package_capabilities_for_project(temp.path());

    assert_eq!(
        capabilities,
        EditorPackageCapabilities {
            can_open_build_window: true,
            can_create_material: true,
            can_create_shader_graph: false,
            can_create_animation_clip: true,
            can_create_timeline: true,
            can_create_ui_document: false,
            can_create_primitive_mesh: true,
        }
    );
}

#[test]
fn app_viewport_types_flow_through_viewport_contract() {
    let main_src = include_str!("../main.rs");
    let contract_src = include_str!("../viewport_contract.rs");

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
        ("action_registry.rs", include_str!("action_registry.rs")),
        ("app_state.rs", include_str!("app_state.rs")),
        ("asset_actions.rs", include_str!("asset_actions.rs")),
        ("build_jobs.rs", include_str!("build_jobs.rs")),
        ("console_actions.rs", include_str!("console_actions.rs")),
        ("live_server.rs", include_str!("live_server.rs")),
        ("play_actions.rs", include_str!("play_actions.rs")),
        ("play_runtime.rs", include_str!("play_runtime.rs")),
        ("profiler_actions.rs", include_str!("profiler_actions.rs")),
        ("render_timer.rs", include_str!("render_timer.rs")),
        ("script_build.rs", include_str!("script_build.rs")),
        ("smoke_mode.rs", include_str!("smoke_mode.rs")),
        ("viewport_input.rs", include_str!("viewport_input.rs")),
        ("viewport_preview.rs", include_str!("viewport_preview.rs")),
        ("viewport_startup.rs", include_str!("viewport_startup.rs")),
        ("viewport_surfaces.rs", include_str!("viewport_surfaces.rs")),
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
    let coordinator_src = include_str!("asset_actions.rs");
    let browser_src = include_str!("asset_actions/browser.rs");
    let edit_src = include_str!("asset_actions/edit.rs");
    let world_src = include_str!("asset_actions/world.rs");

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
    let source = include_str!("../../ui/panels/viewport.slint");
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

#[test]
fn parse_live_route_recognizes_viewport_and_game_view_routes() {
    assert!(matches!(
        parse_live_route(
            r#"{"api":"Acacia.Editor.Viewport.RenderFrame","arguments":{"width":320,"height":180}}"#
        ),
        Some(LiveRoute::RenderFrame {
            surface: LiveSurface::Viewport,
            width: Some(320),
            height: Some(180)
        })
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"api":"Acacia.Editor.GameView.RenderFrame","arguments":{"width":640}}"#
        ),
        Some(LiveRoute::RenderFrame {
            surface: LiveSurface::GameView,
            width: Some(640),
            height: None
        })
    ));
    assert!(matches!(
        parse_live_route(r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"enter"}}"#),
        Some(LiveRoute::GameViewPlay(PlayAction::Enter))
    ));
    assert!(matches!(
        parse_live_route(r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"pause"}}"#),
        Some(LiveRoute::GameViewPlay(PlayAction::Pause))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"resume"}}"#
        ),
        Some(LiveRoute::GameViewPlay(PlayAction::Resume))
    ));
    assert!(matches!(
        parse_live_route(r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"step"}}"#),
        Some(LiveRoute::GameViewPlay(PlayAction::Step))
    ));
    assert!(matches!(
        parse_live_route(r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"stop"}}"#),
        Some(LiveRoute::GameViewPlay(PlayAction::Stop))
    ));
    assert!(matches!(
        parse_live_route(r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"exit"}}"#),
        Some(LiveRoute::GameViewPlay(PlayAction::Invalid))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"api":"Acacia.Editor.GameView.Play","arguments":{"action":"restart"}}"#
        ),
        Some(LiveRoute::GameViewPlay(PlayAction::Invalid))
    ));
    // `action` defaults to a read-only `state` query when omitted.
    assert!(matches!(
        parse_live_route(r#"{"api":"Acacia.Editor.GameView.Play"}"#),
        Some(LiveRoute::GameViewPlay(PlayAction::State))
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"api":"Acacia.Editor.GameView.SendText","arguments":{"text":"Hero"}}"#
        ),
        Some(LiveRoute::GameViewSendText(text)) if text == "Hero"
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"api":"Acacia.Editor.GameView.SendInput","arguments":{"keys":["Enter","Space"]}}"#
        ),
        Some(LiveRoute::GameViewSendInput(Ok(keys)))
            if keys == vec!["Enter".to_string(), "Space".to_string()]
    ));
    assert!(matches!(
        parse_live_route(
            r#"{"api":"Acacia.Editor.GameView.SendInput","arguments":{"keys":"Enter"}}"#
        ),
        Some(LiveRoute::GameViewSendInput(Ok(keys))) if keys == vec!["Enter".to_string()]
    ));
    assert!(matches!(
        parse_live_route(r#"{"api":"Acacia.Editor.GameView.SendInput","arguments":{"keys":[1]}}"#),
        Some(LiveRoute::GameViewSendInput(Err(_)))
    ));
    assert!(matches!(
        parse_live_route(r#"{"api":"Acacia.Editor.Build.BuildScripts","command":true}"#),
        Some(LiveRoute::BuildScripts)
    ));
    assert!(parse_live_route(r#"{"api":"Acacia.Editor.Live.RenderFrame"}"#).is_none());
    assert!(parse_live_route(r#"{"api":"Acacia.Editor.Live.Play"}"#).is_none());
    // Generic host routes without visible-shell state still fall through to dispatch.
    assert!(parse_live_route(r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#).is_none());
    // Malformed input is not a live route either.
    assert!(parse_live_route("not json").is_none());
}

#[test]
fn parse_live_route_recognizes_select_and_scrub() {
    assert!(matches!(
        parse_live_route(
            r#"{"api":"Acacia.Editor.Live.SelectAsset","arguments":{"path":"assets/timelines/Intro.acaciadata"}}"#
        ),
        Some(LiveRoute::SelectAsset { path }) if path == "assets/timelines/Intro.acaciadata"
    ));
    // `t` (short) is accepted for the scrub time.
    assert!(matches!(
        parse_live_route(r#"{"api":"Acacia.Editor.Live.ScrubTimeline","arguments":{"t":2.0}}"#),
        Some(LiveRoute::ScrubTimeline { time }) if (time - 2.0).abs() < 1e-6
    ));
    // `time` (long) is accepted too.
    assert!(matches!(
        parse_live_route(
            r#"{"api":"Acacia.Editor.Live.ScrubTimeline","arguments":{"time":1.5}}"#
        ),
        Some(LiveRoute::ScrubTimeline { time }) if (time - 1.5).abs() < 1e-6
    ));
    // A bare scrub previews the start (t defaults to 0).
    assert!(matches!(
        parse_live_route(r#"{"api":"Acacia.Editor.Live.ScrubTimeline"}"#),
        Some(LiveRoute::ScrubTimeline { time }) if time == 0.0
    ));
}

#[test]
fn encode_png_produces_a_valid_png_and_rejects_size_mismatch() {
    // 2x2 opaque red.
    let rgba = [255u8, 0, 0, 255].repeat(4);
    let png = encode_png(&rgba, 2, 2).unwrap();
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    // A buffer that does not match the claimed dimensions is rejected, not a panic.
    assert!(encode_png(&rgba, 4, 4).is_err());
}

#[test]
fn viewport_surface_metrics_track_physical_pixels() {
    assert_eq!(
        ViewportSurfaceMetrics::from_logical(320.0, 180.0, 2.0).map(|metrics| metrics.size()),
        Some((640, 360))
    );
    assert_eq!(ViewportSurfaceMetrics::from_logical(0.5, 180.0, 2.0), None);
    assert_eq!(
        ViewportSurfaceMetrics::from_logical(5000.0, 5000.0, 2.0).map(|metrics| metrics.size()),
        Some((4096, 4096))
    );
}

#[test]
fn panel_point_maps_to_buffer_pixels_on_hidpi() {
    // World viewport on a 2x display: the buffer tracks the panel size
    // (735x438 logical -> 1470x876 device), so the mapping is a pure
    // logical-to-device scale and the panel center hits the buffer center.
    let (x, y) = panel_point_to_buffer_px(735.0, 438.0, 2.0, 1470, 876, 367.5, 219.0);
    assert!((x - 735.0).abs() < 1.0e-3, "x was {x}");
    assert!((y - 438.0).abs() < 1.0e-3, "y was {y}");
}

#[test]
fn panel_point_maps_through_contain_letterboxing() {
    // Play view forced to a 1920x1080 buffer inside an 800x600-logical
    // panel on a 2x display (1600x1200 device): contain-fit scales the
    // buffer by 1600/1920 and centers it, leaving 150-device-pixel bars
    // above and below. The panel center must map to the buffer center and
    // the top edge of the image to buffer y = 0.
    let (cx, cy) = panel_point_to_buffer_px(800.0, 600.0, 2.0, 1920, 1080, 400.0, 300.0);
    assert!((cx - 960.0).abs() < 1.0e-3, "cx was {cx}");
    assert!((cy - 540.0).abs() < 1.0e-3, "cy was {cy}");
    let (ex, ey) = panel_point_to_buffer_px(800.0, 600.0, 2.0, 1920, 1080, 0.0, 75.0);
    assert!(ex.abs() < 1.0e-3, "ex was {ex}");
    assert!(ey.abs() < 1.0e-3, "ey was {ey}");
}

#[test]
fn game_view_profiles_cover_desktop_and_mobile_preview_shapes() {
    assert_eq!(
        game_view_profile_labels(),
        vec![
            "Free".to_string(),
            "16:9".to_string(),
            "4:3".to_string(),
            "960 x 448".to_string(),
            "Android Portrait".to_string(),
            "Android Landscape".to_string(),
            "iOS Portrait".to_string(),
            "iOS Landscape".to_string(),
        ]
    );
    assert_eq!(game_view_profile(0).unwrap().target.aspect(), 0.0);
    assert!((game_view_profile(1).unwrap().target.aspect() - 16.0 / 9.0).abs() < f32::EPSILON);
    assert!((game_view_profile(2).unwrap().target.aspect() - 4.0 / 3.0).abs() < f32::EPSILON);
    assert!((game_view_profile(3).unwrap().target.aspect() - 960.0 / 448.0).abs() < f32::EPSILON);
    assert!((game_view_profile(4).unwrap().target.aspect() - 9.0 / 20.0).abs() < f32::EPSILON);
    assert!((game_view_profile(5).unwrap().target.aspect() - 20.0 / 9.0).abs() < f32::EPSILON);
    assert!((game_view_profile(6).unwrap().target.aspect() - 9.0 / 19.5).abs() < f32::EPSILON);
    assert!((game_view_profile(7).unwrap().target.aspect() - 19.5 / 9.0).abs() < f32::EPSILON);
    assert!(game_view_profile(-1).is_none());
    assert!(game_view_profile(8).is_none());
}

/// The New Project dialog's template options are entirely data-driven: the
/// row model must mirror `acacia_project::scaffold::bundled_template_presets`
/// (the bundled `samples/*` metadata) in the same order, and the default
/// selection must be a real preset from that list, not a hardcoded index.
#[test]
fn template_preset_rows_mirror_the_bundled_presets_in_order() {
    let expected = acacia_project::scaffold::bundled_template_presets()
        .expect("the bundled sample templates must parse");
    let rows = template_preset_rows();
    assert_eq!(rows.row_count(), expected.len());
    for (row, preset) in rows.iter().zip(expected.iter()) {
        assert_eq!(row.id, preset.id);
        assert_eq!(row.label, preset.label);
    }
}

#[test]
fn default_new_project_template_id_matches_the_bundled_default() {
    let expected = acacia_project::scaffold::default_template_id()
        .expect("a bundled default template must exist");
    assert_eq!(default_new_project_template_id(), expected);
    // The default must also be one of the selectable rows, or the dialog would
    // seed a selection no button ever highlights.
    let rows = template_preset_rows();
    assert!(rows.iter().any(|row| row.id == expected));
}

#[test]
fn game_view_profiles_use_visible_render_surface() {
    let visible = Some(ViewportSurfaceMetrics {
        device_width: 1565,
        device_height: 880,
    });
    assert_eq!(
        game_view_render_metrics(visible, 0, 2.0).map(RenderBufferMetrics::size),
        Some((1565, 880))
    );
    assert_eq!(
        game_view_render_metrics(visible, 3, 2.0),
        Some(RenderBufferMetrics::new(960, 448, 1.0))
    );
    assert_eq!(game_view_render_metrics(None, 0, 2.0), None);
}

#[test]
fn game_view_metrics_fall_back_to_viewport_surface_for_authoring_preview() {
    let fallback = Some(ViewportSurfaceMetrics {
        device_width: 1280,
        device_height: 960,
    });
    assert_eq!(
        game_view_render_metrics_with_fallback(None, fallback, 1, 1.0)
            .map(RenderBufferMetrics::size),
        Some((1280, 720))
    );
    assert_eq!(
        game_view_render_metrics_with_fallback(None, fallback, 3, 1.0),
        Some(RenderBufferMetrics::new(960, 448, 1.0))
    );
    assert_eq!(
        game_view_render_metrics_with_fallback(None, None, 1, 1.0),
        None
    );
}

#[test]
fn play_step_gates_separate_running_from_paused() {
    // The timer steps only while the play session is actively running.
    assert!(play_should_step_state(PlaySessionState::Playing));
    assert!(!play_should_step_state(PlaySessionState::Paused));
    assert!(!play_should_step_state(PlaySessionState::Stopped));
    assert!(!play_should_step_state(PlaySessionState::Failed));

    // A single Step advances exactly from Paused, so it never races the
    // timer's own per-tick step.
    assert!(play_can_step_one_state(PlaySessionState::Paused));
    assert!(!play_can_step_one_state(PlaySessionState::Playing));
    assert!(!play_can_step_one_state(PlaySessionState::Stopped));
    assert!(!play_can_step_one_state(PlaySessionState::Failed));

    for state in [
        PlaySessionState::Stopped,
        PlaySessionState::Starting,
        PlaySessionState::Playing,
        PlaySessionState::Paused,
        PlaySessionState::Stepping,
        PlaySessionState::Stopping,
        PlaySessionState::Failed,
    ] {
        assert!(
            !(play_should_step_state(state) && play_can_step_one_state(state)),
            "clock-step and manual-step must not both be live ({state:?})"
        );
    }
}

#[test]
fn play_failures_remain_stoppable_while_backend_cleanup_is_pending() {
    let cleanup_pending = play_failure_state(true);
    assert_eq!(cleanup_pending, PlaySessionState::Stopping);
    assert!(cleanup_pending.can_stop());
    assert!(!cleanup_pending.can_enter());
    assert!(!play_should_step_state(cleanup_pending));

    let ownership_released = play_failure_state(false);
    assert_eq!(ownership_released, PlaySessionState::Failed);
    assert!(!ownership_released.can_stop());
    assert!(ownership_released.can_enter());
}

#[test]
fn play_cleanup_failures_preserve_backend_errors_and_ownership_mismatch() {
    assert_eq!(
        play_cleanup_failure(
            "exit-play",
            Some("managed drain timed out".to_string()),
            true,
        ),
        Some("exit-play cleanup failed: managed drain timed out".to_string())
    );
    assert_eq!(
        play_cleanup_failure("enter-play", None, true),
        Some("enter-play cleanup did not release the runtime session".to_string())
    );
    assert_eq!(play_cleanup_failure("exit-play", None, false), None);
}

#[test]
fn viewport_consumes_play_snapshot_for_every_active_play_state() {
    for state in [
        PlaySessionState::Starting,
        PlaySessionState::Playing,
        PlaySessionState::Paused,
        PlaySessionState::Stepping,
        PlaySessionState::Stopping,
    ] {
        assert!(
            viewport_should_consume_play_snapshot(state),
            "Viewport must consume live play snapshots while {state:?}"
        );
    }

    assert!(!viewport_should_consume_play_snapshot(
        PlaySessionState::Stopped
    ));
    assert!(!viewport_should_consume_play_snapshot(
        PlaySessionState::Failed
    ));
}

#[test]
fn play_session_state_drives_transport_lifecycle() {
    assert!(PlaySessionState::Stopped.can_enter());
    assert!(PlaySessionState::Failed.can_enter());
    assert!(!PlaySessionState::Playing.can_enter());

    assert!(!PlaySessionState::Stopped.can_stop());
    assert!(PlaySessionState::Starting.can_stop());
    assert!(PlaySessionState::Playing.can_stop());
    assert!(PlaySessionState::Paused.can_stop());
    assert!(PlaySessionState::Stepping.can_stop());
    assert!(PlaySessionState::Stopping.can_stop());
    assert!(!PlaySessionState::Failed.can_stop());

    assert_eq!(
        PlaySessionState::Playing.toggled_pause(),
        Some(PlaySessionState::Paused)
    );
    assert_eq!(
        PlaySessionState::Paused.toggled_pause(),
        Some(PlaySessionState::Playing)
    );
    assert_eq!(PlaySessionState::Stopped.toggled_pause(), None);

    assert!(play_should_step_state(PlaySessionState::Playing));
    assert!(!play_should_step_state(PlaySessionState::Paused));
    assert!(play_can_step_one_state(PlaySessionState::Paused));
    assert!(!play_can_step_one_state(PlaySessionState::Playing));
    assert_eq!(
        play_session_state_label(PlaySessionState::Stepping),
        "Stepping"
    );
}

#[test]
fn play_chrome_state_exposes_exact_transport_capabilities() {
    let stopped = play_chrome_state(PlaySessionState::Stopped);
    assert_eq!(
        stopped,
        PlayChromeState {
            playing: false,
            paused: false,
            can_enter: true,
            can_stop: false,
            can_pause: false,
            can_step: false,
            label: "Stopped",
        }
    );

    let starting = play_chrome_state(PlaySessionState::Starting);
    assert!(starting.playing);
    assert!(starting.can_stop);
    assert!(!starting.can_enter);
    assert!(!starting.can_pause);
    assert!(!starting.can_step);
    assert_eq!(starting.label, "Starting");

    let playing = play_chrome_state(PlaySessionState::Playing);
    assert!(playing.playing);
    assert!(playing.can_stop);
    assert!(playing.can_pause);
    assert!(!playing.can_step);
    assert_eq!(playing.label, "Playing");

    let paused = play_chrome_state(PlaySessionState::Paused);
    assert!(paused.playing);
    assert!(paused.paused);
    assert!(paused.can_stop);
    assert!(paused.can_pause);
    assert!(paused.can_step);
    assert_eq!(paused.label, "Paused");

    let stepping = play_chrome_state(PlaySessionState::Stepping);
    assert!(stepping.playing);
    assert!(stepping.can_stop);
    assert!(!stepping.can_pause);
    assert!(!stepping.can_step);
    assert_eq!(stepping.label, "Stepping");

    let failed = play_chrome_state(PlaySessionState::Failed);
    assert!(!failed.playing);
    assert!(failed.can_enter);
    assert!(!failed.can_stop);
    assert!(!failed.can_pause);
    assert!(!failed.can_step);
    assert_eq!(failed.label, "Failed");
}

#[test]
fn editor_surface_render_predicate_redraws_visible_live_frames() {
    assert!(
        editor_surface_should_render(false, true, 0, false, true),
        "a freshly stepped live frame must redraw a visible surface"
    );
    assert!(
        !editor_surface_should_render(false, true, 0, false, false),
        "an idle visible surface without requests should not redraw"
    );
    assert!(
        editor_surface_should_render(false, true, 1, false, false),
        "explicit frame requests still redraw"
    );
    assert!(
        editor_surface_should_render(false, true, 0, true, false),
        "resize redraws even without a live frame"
    );
    assert!(
        !editor_surface_should_render(false, false, 1, true, true),
        "hidden non-continuous surfaces stay idle"
    );
    assert!(
        editor_surface_should_render(true, false, 0, false, false),
        "continuous drivers such as profiler capture can render while hidden"
    );
    assert!(
        editor_surface_can_poll_pending_readback(false, false),
        "idle surfaces may reuse an already pending readback"
    );
    assert!(
        !editor_surface_can_poll_pending_readback(false, true),
        "a live frame must not be hidden behind stale pending readback"
    );
    assert!(
        !editor_surface_can_poll_pending_readback(true, false),
        "continuous drivers render fresh instead of polling stale readback"
    );
}

#[test]
fn app_shared_state_is_split_from_app_root() {
    let app_root = include_str!("../app.rs")
        .split("\n#[cfg(test)]\nmod tests;")
        .next()
        .expect("app root source prefix");
    let shared_state = include_str!("shared_state.rs");

    assert!(
        app_root.contains("mod shared_state;"),
        "app root must register a focused shared state module"
    );
    assert!(
        app_root.contains("use self::shared_state::{"),
        "app root must re-export the shared state surface for child modules"
    );
    for token in [
        "static THUMBS",
        "static REFLECT",
        "fn request_viewport_frames(",
        "fn editor_surface_should_render(",
        "fn editor_surface_can_poll_pending_readback(",
    ] {
        assert!(
            shared_state.contains(token),
            "shared state module must own `{token}`"
        );
        assert!(!app_root.contains(token), "app root must not own `{token}`");
    }
}

#[test]
fn app_bootstrap_lifecycle_is_split_from_app_root() {
    let app_root = include_str!("../app.rs")
        .split("\n#[cfg(test)]\nmod tests;")
        .next()
        .expect("app root source prefix");
    let bootstrap = include_str!("bootstrap.rs");

    assert!(
        app_root.contains("mod bootstrap;"),
        "app root must register a focused bootstrap module"
    );
    assert!(
        app_root.contains("bootstrap::run()"),
        "public app entry point must delegate to bootstrap"
    );
    assert!(
        !app_root.contains("let startup = create_startup_context()?;"),
        "app root must not own editor startup lifecycle"
    );
    assert!(
        !app_root.contains("window.run()?;"),
        "app root must not own the UI run loop"
    );
    assert!(
        bootstrap.contains("pub(super) fn run()"),
        "bootstrap module must own the app lifecycle entry point"
    );
    assert!(
        bootstrap.contains("let startup = create_startup_context()?;"),
        "bootstrap module must own startup context creation"
    );
    assert!(
        bootstrap.contains("window.run()?;"),
        "bootstrap module must own the UI run loop"
    );
}

#[test]
fn game_view_keyboard_bridge_separates_text_from_key_names() {
    assert_eq!(play_key_name("w").as_deref(), Some("W"));
    assert_eq!(play_key_name("7").as_deref(), Some("Alpha7"));
    assert_eq!(play_key_name("Return").as_deref(), Some("Enter"));
    assert_eq!(play_key_name("Hero"), None);

    assert_eq!(play_text_input("Hero").as_deref(), Some("Hero"));
    assert_eq!(play_text_input("w").as_deref(), Some("w"));
    assert_eq!(play_text_input(" ").as_deref(), Some(" "));
    assert_eq!(play_text_input("Return"), None);
    assert_eq!(play_text_input("\n"), None);
}

fn ids(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn active_after_selection_keeps_clicked_when_present() {
    assert_eq!(active_after_selection(&ids(&["a", "b"]), "a"), "a");
}

#[test]
fn active_after_selection_promotes_survivor_when_clicked_removed() {
    // Ctrl-removing the active node promotes a remaining member so the
    // highlight set stays live.
    assert_eq!(active_after_selection(&ids(&["b", "c"]), "a"), "c");
}

#[test]
fn active_after_selection_falls_back_to_clicked_when_set_emptied() {
    assert_eq!(active_after_selection(&[], "a"), "a");
}

#[test]
fn compute_selection_plain_click_selects_single() {
    let visible = ids(&["a", "b", "c"]);
    let current = ids(&["a", "b"]);
    assert_eq!(
        compute_selection("c", false, false, "a", &current, &visible),
        ids(&["c"])
    );
}

#[test]
fn compute_selection_ctrl_click_toggles_membership() {
    let visible = ids(&["a", "b", "c"]);
    // Add when absent.
    assert_eq!(
        compute_selection("c", true, false, "a", &ids(&["a"]), &visible),
        ids(&["a", "c"])
    );
    // Remove when present.
    assert_eq!(
        compute_selection("a", true, false, "a", &ids(&["a", "c"]), &visible),
        ids(&["c"])
    );
}

#[test]
fn compute_selection_shift_click_selects_inclusive_range() {
    let visible = ids(&["a", "b", "c", "d"]);
    // Anchor before the clicked row.
    assert_eq!(
        compute_selection("c", false, true, "a", &[], &visible),
        ids(&["a", "b", "c"])
    );
    // Anchor after the clicked row (order-independent).
    assert_eq!(
        compute_selection("a", false, true, "c", &[], &visible),
        ids(&["a", "b", "c"])
    );
}

#[test]
fn compute_selection_shift_without_anchor_falls_back_to_single() {
    let visible = ids(&["a", "b", "c"]);
    assert_eq!(
        compute_selection("b", false, true, "", &[], &visible),
        ids(&["b"])
    );
}

#[test]
fn viewport_toggle_additive_adds_picked_when_absent() {
    let current = ids(&["a"]);
    assert_eq!(
        viewport_selection_toggle(Some("b"), &current, true),
        ids(&["a", "b"])
    );
}

#[test]
fn viewport_toggle_additive_removes_picked_when_present() {
    let current = ids(&["a", "b"]);
    assert_eq!(
        viewport_selection_toggle(Some("a"), &current, true),
        ids(&["b"])
    );
}

#[test]
fn viewport_toggle_plain_click_replaces_with_picked() {
    let current = ids(&["a", "b"]);
    assert_eq!(
        viewport_selection_toggle(Some("c"), &current, false),
        ids(&["c"])
    );
}

#[test]
fn viewport_toggle_additive_empty_space_preserves_selection() {
    let current = ids(&["a", "b"]);
    assert_eq!(
        viewport_selection_toggle(None, &current, true),
        ids(&["a", "b"])
    );
}

#[test]
fn viewport_toggle_plain_empty_space_preserves_selection() {
    // The handler short-circuits a plain empty-space click before calling the
    // helper, but the pure function still leaves the set untouched so it can
    // never clear on its own.
    let current = ids(&["a", "b"]);
    assert_eq!(
        viewport_selection_toggle(None, &current, false),
        ids(&["a", "b"])
    );
}

/// Create three top-level world nodes in a fresh project, returning their ids.
/// Mirrors what the hierarchy/viewport tests need: a real service whose snapshot
/// carries the service-authoritative multi-selection set.
fn service_with_three_top_level_nodes(
    project_dir: &Path,
) -> (EditorService, String, String, String) {
    let (mut service, _info) =
        EditorService::create_project(project_dir, None).expect("create project");
    service.new_world(None);
    let make = |service: &mut EditorService| {
        service
            .create_node_with_options(None, NewNodeParent::TopLevel, None, NodeDimension::D3)
            .1
            .expect("created node id")
    };
    let a = make(&mut service);
    let b = make(&mut service);
    let c = make(&mut service);
    (service, a, b, c)
}

/// The world-hierarchy `on_select_node_at` handler feeds an ordered, active-first
/// id list to `EditorService::select_nodes` (the clicked row first, the rest of
/// the multi-selection after). This walks the exact composition the handler runs
/// -- `compute_selection` grows the snapshot's service-authoritative set, then
/// `active_after_selection` picks the active node and the list is rebuilt
/// active-first -- against a real service, asserting the snapshot the sinks
/// render: the clicked node is active and the full set is tracked in order.
#[test]
fn hierarchy_multi_select_orders_service_selected_ids_active_first() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (mut service, a, b, c) =
        service_with_three_top_level_nodes(&temp.path().join("multi-select-project"));

    // Seed a two-node multi-selection (a active). The snapshot is the base the
    // handler reads -- there is no bridge-side selection store any more.
    service.select_nodes(&[a.clone(), b.clone()]);
    let base = service.snapshot().selected_node_ids;
    assert_eq!(base, vec![a.clone(), b.clone()]);

    // Ctrl-click c: the handler grows the set, then reorders active-first before
    // calling select_nodes. `visible` is unused for a ctrl (non-range) click.
    let next = compute_selection(&c, true, false, "", &base, &[]);
    let next_active = active_after_selection(&next, &c);
    let mut ordered = vec![next_active.clone()];
    ordered.extend(next.into_iter().filter(|id| id != &next_active));
    service.select_nodes(&ordered);

    let snapshot = service.snapshot();
    // The clicked row is active and drives the inspector...
    assert_eq!(snapshot.selected_node_id, c);
    // ...and the whole set is tracked, active-first, exactly as passed.
    assert_eq!(
        snapshot.selected_node_ids,
        vec![c.clone(), a.clone(), b.clone()]
    );
    assert_eq!(snapshot.inspector_selection_count, 3);
}

/// A plain (non-modifier) pick of a row that is already part of a multi-selection
/// -- the viewport's plain click-pick, and the hierarchy row's plain
/// `select-node` -- collapses the selection to just that node. Because the set is
/// service-authoritative, the collapse shows through the snapshot the sinks
/// render; previously a bridge-side set lingered, leaving a phantom multi-row
/// highlight and wrongly enabling the single-selection-only Rename / Save as Node
/// Asset gates.
#[test]
fn plain_select_of_multi_selection_member_collapses_snapshot_selection() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (mut service, a, b, c) =
        service_with_three_top_level_nodes(&temp.path().join("collapse-project"));

    service.select_nodes(&[a.clone(), b.clone(), c.clone()]);
    let snapshot = service.snapshot();
    assert_eq!(
        snapshot.selected_node_ids,
        vec![a.clone(), b.clone(), c.clone()]
    );
    assert_eq!(snapshot.inspector_selection_count, 3);

    // Plain-pick member b (what the shell now issues for a viewport plain click):
    // the set collapses to just b.
    service.select_node(&b);
    let snapshot = service.snapshot();
    assert_eq!(snapshot.selected_node_id, b);
    assert_eq!(snapshot.selected_node_ids, vec![b.clone()]);
    // Rename / Save as Node Asset gate on this being 1 again.
    assert_eq!(snapshot.inspector_selection_count, 1);
}

/// `on_select_node_for_context` preserves a multi-selection when the clicked row
/// is already a member: the set is kept (as a set) and only the active node moves
/// onto the clicked row. This is the Unity-parity rule that keeps count>1 -- so
/// Rename / Save as Node Asset stay disabled and Duplicate/Delete keep acting on
/// the whole set -- while single-target menu actions point at the clicked row.
#[test]
fn context_click_on_selected_member_preserves_set_and_moves_active() {
    use std::collections::HashSet;

    let temp = tempfile::tempdir().expect("tempdir");
    let (mut service, a, b, c) =
        service_with_three_top_level_nodes(&temp.path().join("context-preserve-project"));

    service.select_nodes(&[a.clone(), b.clone(), c.clone()]);

    // The precise sequence on_select_node_for_context runs when the clicked id
    // (b) is a member of the current selection: rebuild the set clicked-first and
    // re-select.
    let selected = service.snapshot().selected_node_ids;
    assert!(selected.iter().any(|id| id == &b));
    let mut ordered = vec![b.clone()];
    ordered.extend(selected.into_iter().filter(|id| id != &b));
    service.select_nodes(&ordered);

    let snapshot = service.snapshot();
    // The active node moved onto the clicked row (single-target menu actions and
    // the inspector follow the active id)...
    assert_eq!(snapshot.selected_node_id, b);
    assert_eq!(snapshot.selected_node_ids.first(), Some(&b));
    // ...but the full selection is preserved as a set: count stays 3, so Rename /
    // Save as Node Asset stay disabled and Duplicate/Delete act on all three.
    assert_eq!(
        snapshot
            .selected_node_ids
            .iter()
            .cloned()
            .collect::<HashSet<_>>(),
        HashSet::from([a, b.clone(), c])
    );
    assert_eq!(snapshot.inspector_selection_count, 3);
}

/// `on_select_node_for_context` replaces the selection when the clicked row is
/// NOT part of it -- exactly today's plain-select behavior -- so right-clicking
/// outside the current selection targets just that row.
#[test]
fn context_click_outside_selection_replaces_with_clicked_row() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (mut service, a, b, c) =
        service_with_three_top_level_nodes(&temp.path().join("context-replace-project"));

    service.select_nodes(&[a.clone(), b.clone()]);

    // The clicked id (c) is not a member, so the handler falls to the plain
    // replace branch (`service.select_node`).
    let selected = service.snapshot().selected_node_ids;
    assert!(!selected.iter().any(|id| id == &c));
    service.select_node(&c);

    let snapshot = service.snapshot();
    assert_eq!(snapshot.selected_node_id, c);
    assert_eq!(snapshot.selected_node_ids, vec![c]);
    assert_eq!(snapshot.inspector_selection_count, 1);
}

#[test]
fn reparent_mark_status_uses_node_name_when_present() {
    assert_eq!(reparent_mark_status("Camera"), "Marked: Camera");
}

#[test]
fn reparent_mark_status_falls_back_for_unnamed_node() {
    assert_eq!(reparent_mark_status(""), "Marked: (unnamed node)");
}

#[test]
fn inspector_row_stamp_matches_the_slint_row_stamp_concatenation() {
    // Must byte-for-byte match `FieldEditorRow.row-stamp` in inspector.slint
    // (target-id + "\n" + target-type + "\n" + component + "\n" + field-key +
    // "\n" + raw-value), with an empty raw-value: every commit path that
    // reports a field error (transform/component/script/asset scalar edits)
    // only ever reaches a "text"/"vec2"/"vec3"/"euler" row, none of which
    // populate `raw_value` (see dock/sinks/inspector.rs's InspectorRow
    // construction -- only "asset"/"node"/"flags" rows set it).
    assert_eq!(
        inspector_row_stamp("node-1", "node", "", "rotation"),
        "node-1\nnode\n\nrotation\n"
    );
    assert_eq!(
        inspector_row_stamp("node-1", "node", "AudioListener", "gain"),
        "node-1\nnode\nAudioListener\ngain\n"
    );
}

#[test]
fn project_relative_path_rebases_paths_inside_the_project() {
    let root = PathBuf::from("/projects/samples/scaffold-project");
    let picked = root.join("assets/x.wav");
    assert_eq!(
        project_relative_path(&root, &picked),
        Some("assets/x.wav".to_string())
    );
}

#[test]
fn project_relative_path_rejects_paths_outside_the_project() {
    let root = PathBuf::from("/projects/samples/scaffold-project");
    let picked = Path::new("/elsewhere/x.wav");
    assert_eq!(project_relative_path(&root, picked), None);
}

#[test]
fn project_relative_path_joins_nested_subdirectories() {
    let root = PathBuf::from("/projects/samples/scaffold-project");
    let picked = root.join("assets/audio/sfx/jump.wav");
    assert_eq!(
        project_relative_path(&root, &picked),
        Some("assets/audio/sfx/jump.wav".to_string())
    );
}

#[test]
fn world_open_argument_rebases_a_pick_inside_the_project() {
    let root = PathBuf::from("/projects/world-game");
    let picked = root.join("assets/worlds/level1.acacia");
    assert_eq!(
        world_open_argument(&root, &picked),
        Ok("assets/worlds/level1.acacia".to_string())
    );
}

#[test]
fn world_open_argument_rejects_a_pick_outside_the_project() {
    let root = PathBuf::from("/projects/world-game");
    let picked = Path::new("/elsewhere/level1.acacia");
    let err = world_open_argument(&root, picked).unwrap_err();
    assert!(err.contains("outside the project"), "message: {err}");
}

#[test]
fn save_world_as_filename_seed_uses_the_document_file_name() {
    assert_eq!(
        save_world_as_filename_seed(Some("assets/worlds/level1.acacia")),
        "level1.acacia"
    );
}

#[test]
fn save_world_as_filename_seed_handles_a_bare_file_name() {
    assert_eq!(
        save_world_as_filename_seed(Some("world.acacia")),
        "world.acacia"
    );
}

#[test]
fn save_world_as_filename_seed_falls_back_when_no_document_is_open() {
    assert_eq!(save_world_as_filename_seed(None), "untitled.acacia");
}

#[test]
fn save_world_as_filename_seed_falls_back_on_a_trailing_separator() {
    // A path that ends in a slash has no file-name segment; the default name
    // keeps the dialog seeded instead of opening with an empty field.
    assert_eq!(
        save_world_as_filename_seed(Some("assets/worlds/")),
        "untitled.acacia"
    );
}

#[test]
fn array_path_strips_only_a_trailing_index_suffix() {
    // Element rows arrive as "field[i]"; the bare array path drops the suffix.
    assert_eq!(array_path_from_field_key("waypoints[2]"), "waypoints");
    // Header rows already carry the bare name and pass through untouched.
    assert_eq!(array_path_from_field_key("waypoints"), "waypoints");
    // Only the trailing index is removed, so nested paths keep their indices.
    assert_eq!(
        array_path_from_field_key("path[0].points[3]"),
        "path[0].points"
    );
    assert_eq!(
        array_path_from_field_key("dictionary_targets[2].Value"),
        "dictionary_targets"
    );
    assert_eq!(
        array_path_from_field_key("aggregate_targets[1].Holder.Target"),
        "aggregate_targets"
    );
}

#[test]
fn array_op_maps_insert_and_remove() {
    assert_eq!(
        component_array_op_from("insert", -1),
        Some(ComponentArrayOp::Insert)
    );
    // Insert ignores the index entirely (it always appends).
    assert_eq!(
        component_array_op_from("insert", 5),
        Some(ComponentArrayOp::Insert)
    );
    assert_eq!(
        component_array_op_from("remove", 2),
        Some(ComponentArrayOp::Remove(2))
    );
}

#[test]
fn array_op_maps_moves_and_guards_top_of_list() {
    assert_eq!(
        component_array_op_from("move-up", 2),
        Some(ComponentArrayOp::Move { from: 2, to: 1 })
    );
    assert_eq!(
        component_array_op_from("move-down", 2),
        Some(ComponentArrayOp::Move { from: 2, to: 3 })
    );
    // Move-up at the top of the list is a no-op (the service guards the
    // bottom; the row count is not available to guard it in the wire).
    assert_eq!(component_array_op_from("move-up", 0), None);
}

#[test]
fn array_op_rejects_unknown_op_and_negative_positional_index() {
    assert_eq!(component_array_op_from("shuffle", 0), None);
    assert_eq!(component_array_op_from("remove", -1), None);
    assert_eq!(component_array_op_from("move-down", -1), None);
}

/// The "open recent" handler short-circuits to "already open" when the picked
/// entry resolves to the current project. The comparison canonicalizes both
/// sides so a recents entry (stored canonical) matches a loaded root reported
/// via a non-canonical (e.g. `.`-suffixed) path, and a different directory or
/// a missing path is reported as not-current.
#[test]
fn project_path_matches_current_canonicalizes_and_distinguishes() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project = temp.path().join("project");
    let other = temp.path().join("other");
    std::fs::create_dir(&project).expect("create project dir");
    std::fs::create_dir(&other).expect("create other dir");

    // Same directory addressed two ways canonicalizes to a match.
    assert!(project_path_matches_current(&project.join("."), &project));
    // A different existing directory is not the current project.
    assert!(!project_path_matches_current(&other, &project));
    // A missing candidate falls back to a plain comparison: equal raw paths
    // still match, an unequal one does not.
    let missing = temp.path().join("missing");
    assert!(project_path_matches_current(&missing, &missing));
    assert!(!project_path_matches_current(&missing, &project));
}

/// The inspector's `on_edit_asset_field` handler routes an asset-target edit
/// to `EditorService::set_asset_field` with the row's raw `field_key` and the
/// committed value. This exercises that exact call against a real material
/// project the way the wired handler does: it must rewrite the source file,
/// succeed, and return the World/Assets/Inspector/Console/History refresh
/// hints the apply path relies on.
#[test]
fn edit_asset_field_dispatch_rewrites_material_and_refreshes_surfaces() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project_dir = temp.path().join("dispatch-project");
    let (mut service, _info) =
        EditorService::create_project(&project_dir, None).expect("create project");
    let (create_result, material_id) = service.create_material("Metal", [1.0, 1.0, 1.0, 1.0]);
    assert!(create_result.is_success(), "material create should succeed");
    let asset_id = material_id.expect("created material id");

    // The shell sets the asset as the inspector target before any field edit;
    // mirror that so the dispatch context matches the live handler.
    let select = service.select_asset(&asset_id);
    assert!(select.is_success(), "asset selection should succeed");

    // This is the precise call `on_edit_asset_field` makes: the raw TOML key
    // (`base_color`, no "Material" prefix) and the committed value.
    let result = service.set_asset_field(&asset_id, "base_color", "1, 0, 0, 1");
    assert!(
        result.is_success(),
        "asset-field dispatch should succeed: {}",
        result.message
    );
    assert!(
        result.refresh_hints.contains(&EditorRefreshHint::World)
            && result.refresh_hints.contains(&EditorRefreshHint::Assets)
            && result.refresh_hints.contains(&EditorRefreshHint::Inspector)
            && result.refresh_hints.contains(&EditorRefreshHint::Console)
            && result.refresh_hints.contains(&EditorRefreshHint::History),
        "asset-field dispatch should request every surface the apply path refreshes: {:?}",
        result.refresh_hints
    );

    // The edited key reaches the on-disk material source verbatim.
    let source_rel = service
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.id == asset_id)
        .map(|asset| asset.path)
        .expect("material asset in snapshot");
    let source =
        std::fs::read_to_string(project_dir.join(source_rel)).expect("read material source file");
    assert!(
        source.contains("base_color = [1.0, 0.0, 0.0, 1.0]"),
        "edited base_color should be written to the material source: {source}"
    );

    // An unknown key is rejected to the console without panicking, matching the
    // handler's reliance on the service to validate rather than the shell.
    let rejected = service.set_asset_field(&asset_id, "not_a_material_field", "1");
    assert!(
        !rejected.is_success(),
        "unknown asset field should be rejected, not applied"
    );
}

/// The Window-menu `on_select_project_settings` handler and the inspector's
/// `on_edit_project_setting` handler dispatch to
/// `EditorService::select_project_settings` / `set_project_setting`, with the
/// shell's real injected provider categories. This walks that exact path:
/// the shell injects `project_settings_categories`, selects the
/// project-settings target (so the inspector renders one section per
/// category), then commits a physics-gravity edit through the qualified
/// field-key the inspector row carries verbatim. The edit must succeed,
/// refresh the inspector, and reach the on-disk physics settings file — the
/// flow the user drives by hand (open Project Settings, edit gravity, check
/// `settings/project/physics.acaciadata`).
#[test]
fn project_settings_dispatch_selects_and_rewrites_physics_gravity() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project_dir = temp.path().join("settings-project");
    let (service, _info) =
        EditorService::create_project(&project_dir, None).expect("create project");
    // Exactly what `build_host` injects: the production provider categories.
    let mut service = service.with_settings_categories(project_settings_categories());

    // `on_select_project_settings` switches the inspector to the settings
    // target; the sections it renders are the injected categories, so Physics
    // (a shell-linked provider) must be present.
    let select = service.select_project_settings();
    assert!(
        select.is_success(),
        "select project settings should succeed"
    );
    let snapshot = service.snapshot();
    assert_eq!(snapshot.inspector_target_type, "project-settings");
    assert!(
        snapshot
            .inspector_sections
            .iter()
            .any(|section| section.title == "Physics"),
        "the injected Physics category should render a settings section: {:?}",
        snapshot
            .inspector_sections
            .iter()
            .map(|section| section.title.clone())
            .collect::<Vec<_>>()
    );
    // Input is a newly-linked provider whose schema has fields, so its
    // category must also render a section (Navigation's schema is empty, so
    // it intentionally renders none and is not asserted here).
    assert!(
        snapshot
            .inspector_sections
            .iter()
            .any(|section| section.title == "Input"),
        "the injected Input category should render a settings section: {:?}",
        snapshot
            .inspector_sections
            .iter()
            .map(|section| section.title.clone())
            .collect::<Vec<_>>()
    );

    // The precise call `on_edit_project_setting` makes: the category-qualified
    // field key the inspector row carries (`physics/gravity`) and the committed
    // value. Gravity is a Vec3 row, committed as a comma-separated triple.
    let result = service.set_project_setting("physics/gravity", "0, -20, 0");
    assert!(
        result.is_success(),
        "project-setting dispatch should succeed: {}",
        result.message
    );
    assert!(
        result.refresh_hints.contains(&EditorRefreshHint::Inspector)
            && result.refresh_hints.contains(&EditorRefreshHint::Console)
            && result.refresh_hints.contains(&EditorRefreshHint::History),
        "project-setting dispatch should request the surfaces the apply path refreshes: {:?}",
        result.refresh_hints
    );

    // The edit lands in the provider's settings file, creating it if the fresh
    // project did not scaffold one.
    let settings_path = project_dir
        .join("settings/project")
        .join("physics.acaciadata");
    let source = std::fs::read_to_string(&settings_path)
        .expect("physics settings file should exist after the edit");
    assert!(
        source.contains("gravity"),
        "edited gravity should be written to the physics settings file: {source}"
    );

    // An unknown qualified key is rejected without mutating, matching the
    // handler's reliance on the service to validate.
    let rejected = service.set_project_setting("physics/not_a_field", "1");
    assert!(
        !rejected.is_success(),
        "unknown project-setting field should be rejected, not applied"
    );
}

/// `note_settings_apply_on_next_play` is the "applies on next play" surface:
/// it must drop a console hint after a *successful* settings edit while a play
/// session is active, and stay silent otherwise (not playing, or a failed /
/// no-op edit). Mirrors what the `on_edit_project_setting` wire does after the
/// service write.
#[test]
fn settings_edit_while_playing_hints_applies_on_next_play() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project_dir = temp.path().join("hint-project");
    let (service, _info) =
        EditorService::create_project(&project_dir, None).expect("create project");
    let mut service = service.with_settings_categories(project_settings_categories());

    let hint = "Settings change applies on next play.";
    let console_has_hint = |service: &EditorService| {
        service
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message == hint)
    };

    // Not playing: a successful edit drops no hint.
    let edit = service.set_project_setting("physics/gravity", "0, -20, 0");
    note_settings_apply_on_next_play(&mut service, &edit, false);
    assert!(
        !console_has_hint(&service),
        "no hint should appear when nothing is playing"
    );

    // Playing + successful edit: the hint is surfaced.
    let edit = service.set_project_setting("physics/gravity", "0, -15, 0");
    assert!(edit.is_success());
    note_settings_apply_on_next_play(&mut service, &edit, true);
    assert!(
        console_has_hint(&service),
        "a successful edit while playing should hint that it applies next play"
    );

    // Playing but the edit failed: no hint (the change never landed).
    let failed = EditorCommandResult::failed(
        "bad",
        "settings",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Console],
    );
    let before = service.snapshot().console_entries.len();
    note_settings_apply_on_next_play(&mut service, &failed, true);
    assert_eq!(
        service.snapshot().console_entries.len(),
        before,
        "a failed edit must not emit the apply-on-next-play hint"
    );
}

/// Pull the `kebab-case` callback names a Slint MenuBar block fires. Matches
/// `EditorBridge.<name>(` (a callback invocation) but skips `EditorBridge.<x> =`
/// property writes (e.g. the Rename item's `renaming-node-id = …`), which are
/// covered by the snapshot/view-state mirror, not the action forwarders.
fn menu_callbacks(menubar_src: &str) -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    let mut rest = menubar_src;
    while let Some(pos) = rest.find("EditorBridge.") {
        rest = &rest[pos + "EditorBridge.".len()..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        let after = &rest[name.len()..];
        // A callback invocation is followed by `(`; a property write by ` =`.
        if after.trim_start().starts_with('(') {
            names.insert(name);
        }
    }
    names
}

/// Slice the verbatim MenuBar block out of `dock/region.slint` (the floating
/// window's copy). The block spans the first `MenuBar {` to the PanelBody
/// comment that follows it; parsing the source rather than the live component
/// keeps the test backend-free.
fn floating_menubar_block(region_src: &str) -> &str {
    let start = region_src
        .find("MenuBar {")
        .expect("FloatingPanelWindow must declare a MenuBar");
    let tail = &region_src[start..];
    let end = tail
        .find("// Absolute geometry, mirroring DockLeaf")
        .expect("MenuBar block must precede the PanelBody geometry comment");
    &tail[..end]
}

/// Slice the `wire_floating_action_forwarders` body out of its owner module.
fn forwarder_block(forwarder_src: &str) -> &str {
    let start = forwarder_src
        .find("fn wire_floating_action_forwarders")
        .expect("forwarder fn must exist");
    &forwarder_src[start..]
}

#[test]
fn floating_panel_lifecycle_is_split_from_dock_callbacks() {
    let app_src = include_str!("../app.rs");
    let dock_actions_src = include_str!("dock_actions.rs");
    let dock_floating_src = include_str!("dock_floating.rs");

    assert!(
        app_src.contains("mod dock_floating;"),
        "floating panel lifecycle must have a focused app module"
    );
    for token in [
        "FLOATING_WINDOWS",
        "for_each_floating_window",
        "find_floating_window_map",
        "restore_floating_panels",
        "show_floating_panel_inner",
        "order_window_front",
    ] {
        assert!(
            dock_floating_src.contains(token),
            "dock_floating must own `{token}`"
        );
        assert!(
            !dock_actions_src.contains(token),
            "dock action callbacks must not own floating lifecycle token `{token}`"
        );
    }
}

/// Every callback the floating window's MenuBar fires must have a matching
/// `on_<name>` forwarder in `wire_floating_action_forwarders`, or activating
/// that menu item from a floated window is a silent no-op (the floating
/// bridge's callback is unconnected). This is the exact bug class behind the
/// originally-inert Edit > Project Settings entry; the source-level guard
/// fails the build if a future MenuBar item is added without its forwarder.
#[test]
fn floating_menu_callbacks_are_all_forwarded() {
    let region_src = include_str!("../../ui/dock/region.slint");
    let forwarder_src = include_str!("floating_forwarders.rs");
    let menubar = floating_menubar_block(region_src);
    let forwarders = forwarder_block(forwarder_src);

    let fired = menu_callbacks(menubar);
    assert!(
        fired.contains("enter-play")
            && fired.contains("select-project-settings")
            && fired.contains("toggle-panel"),
        "sanity: parsed MenuBar should fire the known Edit/Window callbacks: {fired:?}"
    );

    let missing: Vec<&String> = fired
        .iter()
        .filter(|name| {
            let on_ident = format!("on_{}", name.replace('-', "_"));
            !forwarders.contains(&on_ident)
        })
        .collect();
    assert!(
        missing.is_empty(),
        "floating MenuBar fires callbacks with no forwarder in \
             wire_floating_action_forwarders (their menu items are inert on a \
             floated window): {missing:?}"
    );
}

/// The Window menu iterates `EditorBridge.window-menu`; a freshly floated
/// window must receive that model or its Window menu shows only the static
/// "Reset Layout". The dock keeps the menu in one persistent `Rc<VecModel>`
/// that `push_models` mutates in place, and `bind_menu_models` hands the
/// floating bridge that same `ModelRc`, so the menu stays live. Assert the
/// `dock/region.slint` Window menu still drives off `window-menu` (the model
/// `bind_menu_models` shares) so the share target cannot silently drift.
#[test]
fn floating_window_menu_iterates_the_shared_model() {
    let region_src = include_str!("../../ui/dock/region.slint");
    let menubar = floating_menubar_block(region_src);
    assert!(
        menubar.contains("for entry in EditorBridge.window-menu"),
        "floating Window menu must iterate the shared window-menu model that \
             bind_menu_models hands to the floating bridge"
    );
    assert!(
        menubar.contains("for entry in EditorBridge.recent-project-rows"),
        "floating Open Recent menu must iterate the recent-project-rows model \
             that bind_menu_models / refresh_recent_project_rows seed and re-mirror"
    );
}

/// The "New Data Asset" submenu's type list is dynamic: it iterates the
/// `data-asset-types` model the sink populates from the snapshot, and gates an
/// empty list to a disabled Build-Scripts hint. Assert both the main and the
/// floating MenuBars drive off that model so the verbatim-duplicate menus stay
/// in sync (and a freshly built schema reaches the picker without a reload).
/// Also assert the assets panel's browser-ctx ContextMenuArea iterates the same
/// model so the right-click "New <Type>" items stay in sync with the MenuBar.
#[test]
fn new_data_asset_menu_iterates_the_dynamic_type_list() {
    let main_src = include_str!("../../ui/main.slint");
    let region_src = include_str!("../../ui/dock/region.slint");
    let assets_src = include_str!("../../ui/panels/assets.slint");
    for (name, src) in [
        ("main.slint", main_src),
        ("region.slint", region_src),
        ("assets.slint", assets_src),
    ] {
        assert!(
            src.contains("for type-name in EditorBridge.data-asset-types: MenuItem"),
            "{name} New Data Asset menu must iterate the data-asset-types model"
        );
        assert!(
            src.contains("EditorBridge.create-data-asset(type-name)"),
            "{name} New Data Asset items must fire create-data-asset with the type"
        );
        assert!(
            src.contains("if EditorBridge.data-asset-types.length == 0"),
            "{name} New Data Asset menu must gate an empty schema to a hint item"
        );
    }
}

/// INVARIANT: assets panel actions live on NATIVE right-click context menus,
/// not the old `AssetBrowserActionsButton` / `AssetActionsButton` ellipsis
/// buttons and the hand-rolled PopupWindow menus. Two panel-level
/// ContextMenuAreas replace them: `browser-ctx` for the panel background
/// (creation / import / view actions) and `item-ctx` for individual asset
/// items (open / reveal / instantiate / reimport / move / delete). Both
/// have `enabled: false` so the auto-trigger is dead; `browser-ctx` is
/// shown from a background TouchArea and `item-ctx` is shown from the
/// tile/row TouchAreas after selecting the asset.
#[test]
fn asset_actions_use_native_context_menus() {
    let assets_src = include_str!("../../ui/panels/assets.slint");
    // Tombstone: the ellipsis button components and the PopupWindow menus
    // (plus their detached anchors) are gone.
    assert!(
        !assets_src.contains("AssetBrowserActionsButton"),
        "the AssetBrowserActionsButton ellipsis component must be removed from assets.slint"
    );
    assert!(
        !assets_src.contains("AssetActionsButton"),
        "the AssetActionsButton ellipsis component must be removed from assets.slint"
    );
    assert!(
        !assets_src.contains("browser-menu"),
        "the hand-rolled browser-menu PopupWindow must be removed from assets.slint"
    );
    assert!(
        !assets_src.contains("asset-item-menu"),
        "the hand-rolled asset-item-menu PopupWindow (and its anchor) must be removed"
    );

    // Presence: browser-ctx and item-ctx ContextMenuAreas, both with auto-
    // trigger disabled.
    assert_eq!(
        assets_src
            .matches("browser-ctx := ContextMenuArea {")
            .count(),
        1,
        "assets panel must have one browser-ctx ContextMenuArea for panel-background right-click"
    );
    assert_eq!(
        assets_src.matches("item-ctx := ContextMenuArea {").count(),
        1,
        "assets panel must have one item-ctx ContextMenuArea for per-asset right-click"
    );
    // Both ContextMenuAreas have enabled: false so the auto-trigger is dead.
    assert!(
        assets_src.matches("enabled: false;").count() >= 2,
        "both ContextMenuAreas must have enabled: false so the auto-trigger is dead"
    );

    // browser-ctx carries all creation, import, and view-toggle actions.
    for title in [
        "New Folder",
        "New Material",
        "New Shader Graph",
        "New Animation Clip",
        "New UI Document",
        "New Script",
        "New Cube",
        "New Sphere",
        "New Plane",
        "New Capsule",
        "Import Asset…",
        "Refresh Database",
        "Reimport Stale Assets",
        "Thumbnail Grid",
        "Dense List",
    ] {
        assert!(
            assets_src.contains(&format!("title: \"{title}\";")),
            "browser-ctx must carry the `{title}` action as a MenuItem title"
        );
    }

    // item-ctx carries all per-asset actions.
    for title in [
        "Open",
        "Reveal in File Manager",
        "Instantiate",
        "Reimport",
        "Move",
        "Delete",
    ] {
        assert!(
            assets_src.contains(&format!("title: \"{title}\";")),
            "item-ctx must carry the `{title}` action as a MenuItem title"
        );
    }

    // View-toggle items keep their enabled gates from the popup (so only the
    // inactive mode is offered as a clickable option).
    assert!(
        assets_src.contains("enabled: EditorBridge.assets-list-view;"),
        "Thumbnail Grid must be enabled only when list view is active (switching away from it)"
    );
    assert!(
        assets_src.contains("enabled: !EditorBridge.assets-list-view;"),
        "Dense List must be enabled only when grid view is active (switching away from it)"
    );

    // The Instantiate item keeps its kind gate, now on the canonical "Node"
    // kind (unified with the registry/importer type name).
    assert!(
        assets_src.contains("enabled: EditorBridge.selected-asset-kind == \"Node\";"),
        "Instantiate must stay gated on selected-asset-kind == Node"
    );

    for (title, condition) in [
        ("New Material", "EditorBridge.can-create-material"),
        ("New Shader Graph", "EditorBridge.can-create-shader-graph"),
        (
            "New Animation Clip",
            "EditorBridge.can-create-animation-clip",
        ),
        ("New Timeline", "EditorBridge.can-create-timeline"),
        ("New UI Document", "EditorBridge.can-create-ui-document"),
        ("New Cube", "EditorBridge.can-create-primitive-mesh"),
        ("New Sphere", "EditorBridge.can-create-primitive-mesh"),
        ("New Plane", "EditorBridge.can-create-primitive-mesh"),
        ("New Capsule", "EditorBridge.can-create-primitive-mesh"),
    ] {
        assert!(
                item_has_presence_condition(assets_src, title, condition),
                "assets panel native context menu `{title}` must be absent unless `{condition}` is true"
            );
    }

    // The tile/row right-click branches select the asset BEFORE showing the
    // menu (items act on the selection and the native menu blocks
    // synchronously). Check the ordering via the first occurrence of the
    // right-button branch pattern.
    let down_pos = assets_src
        .find("event.button == PointerEventButton.right")
        .expect("tile/row TouchAreas must add a right-button branch");
    let branch = &assets_src[down_pos..];
    let select_pos = branch
        .find("EditorBridge.select-asset(tile.id);")
        .expect("the right-click branch must select the asset before show()");
    let show_pos = branch
        .find("item-ctx.show(")
        .expect("the right-click branch must show item-ctx");
    assert!(
        select_pos < show_pos,
        "the right-click branch must select the asset BEFORE item-ctx.show() so the \
             synchronously-blocking native menu's items act on the freshly-selected asset"
    );
    // The overlay tooltip is cleared so it does not linger over the native menu.
    assert!(
        branch[..show_pos].contains("Tooltips.tooltip-text = \"\";"),
        "the right-click branch must clear the overlay tooltip before item-ctx.show()"
    );
}

/// INVARIANT: inspector component section actions live on a NATIVE right-click
/// context menu on the section header AND a visible icon-button affordance
/// (dogfood finding E14 — a hidden-only right-click gesture gave zero on-screen
/// discoverability). The `ComponentActionMenuButton` component and the
/// hand-rolled `component-menu` PopupWindow from an earlier design stay gone; a
/// `ContextMenuArea` (`comp-ctx`) inside each `SectionHeader` hosts a `Menu`
/// whose Reset Component / Remove Component / Remove Script items are each
/// built conditionally on `root.item.script` (an `if`, not merely `enabled:`),
/// so a section never shows a permanently-greyed, inapplicable action. Both a
/// small `FlatButton` (the visible affordance) and a right-button-down branch
/// on the header show the same `comp-ctx` menu; both are gated on the same
/// condition (node-target, is-removable, not a multi-node selection).
/// `enabled: false` kills the ContextMenuArea's own auto-trigger; `show()` is
/// the last statement of each caller so the synchronously-blocking native
/// NSMenu sees the correct state.
#[test]
fn component_actions_use_native_context_menu() {
    let inspector_src = include_str!("../../ui/panels/inspector.slint");

    // Tombstone: the old ellipsis button component and the component-menu
    // PopupWindow are gone from inspector.slint (the new affordance is an
    // inline FlatButton, not a named component of its own).
    assert!(
        !inspector_src.contains("ComponentActionMenuButton"),
        "the per-section ellipsis ComponentActionMenuButton must be removed from inspector.slint"
    );
    assert!(
        !inspector_src.contains("component-menu"),
        "the hand-rolled component-menu PopupWindow must be removed from inspector.slint"
    );

    // Presence: a comp-ctx ContextMenuArea with auto-trigger disabled. It lives
    // inside SectionHeader so every section row gets its own instance.
    assert!(
        inspector_src.contains("comp-ctx := ContextMenuArea {"),
        "SectionHeader must contain a comp-ctx ContextMenuArea for right-click actions"
    );
    assert!(
            inspector_src.contains("enabled: false;"),
            "the comp-ctx ContextMenuArea auto-trigger must be disabled; the button/TouchArea show it via show()"
        );

    // The Menu carries all three action titles (Reset Component and Remove Component
    // for regular sections, Remove Script for script sections).
    for title in ["Reset Component", "Remove Component", "Remove Script"] {
        assert!(
            inspector_src.contains(&format!("title: \"{title}\";")),
            "comp-ctx must carry the `{title}` action as a MenuItem title"
        );
    }

    // Reset Component and Remove Component are only BUILT for non-script
    // sections (not merely disabled): a script section's menu never contains
    // them at all.
    assert!(
        inspector_src.contains("if !root.item.script: MenuItem {"),
        "Reset Component and Remove Component must be gated with `if !root.item.script`"
    );
    // Remove Script is only built for script sections.
    assert!(
        inspector_src.contains("if root.item.script: MenuItem {"),
        "Remove Script must be gated with `if root.item.script`"
    );

    // Each item fires the same callback the popup row fired.
    for call in [
        "EditorBridge.reset-component(root.item.component);",
        "EditorBridge.remove-component(root.item.component);",
        "EditorBridge.detach-script(root.item.component);",
    ] {
        assert!(
            inspector_src.contains(call),
            "comp-ctx must keep firing `{call}`"
        );
    }

    // A visible affordance button shows the same menu (dogfood finding E14):
    // the ellipsis-vertical glyph, and at least two call sites for
    // `comp-ctx.show(` (the button's click, and the header's right-click).
    assert!(
        inspector_src.contains("icon: Icons.ellipsis-vertical;"),
        "SectionHeader must expose a visible ellipsis-vertical affordance button for comp-ctx"
    );
    assert!(
        inspector_src.matches("comp-ctx.show(").count() >= 2,
        "both the visible button and the right-click branch must show comp-ctx"
    );

    // The section title TouchArea toggles fold on left click for every
    // section. The right-click menu branch is still gated on the same
    // condition the old button used (node-target, is-removable, not
    // multi-node-selection).
    assert!(
        inspector_src.contains("EditorBridge.toggle-section-fold(root.item.field-key);"),
        "the section title TouchArea must toggle inspector section fold state"
    );
    for token in [
        "root.node-target",
        "root.item.is-removable",
        "!root.multi-node-target",
        "event.button == PointerEventButton.right",
    ] {
        assert!(
            inspector_src.contains(token),
            "the right-click branch must keep `{token}`"
        );
    }

    let touch_pos = inspector_src
        .find("TouchArea {\n        x: root.title-x;")
        .expect("SectionHeader title TouchArea must start at title-x");
    let branch_pos = inspector_src[touch_pos..]
        .find("event.button == PointerEventButton.right")
        .expect("SectionHeader title TouchArea must contain the right-click branch");
    let title_left_branch = &inspector_src[touch_pos..touch_pos + branch_pos];
    for token in [
        "event.button == PointerEventButton.left",
        "event.kind == PointerEventKind.up",
        "EditorBridge.toggle-section-fold(root.item.field-key);",
    ] {
        assert!(
            title_left_branch.contains(token),
            "the title TouchArea left-click branch must contain `{token}`"
        );
    }

    // The tooltip is cleared before show() (ordering guard).
    let down_pos = inspector_src
        .find("event.button == PointerEventButton.right")
        .expect("SectionHeader must add a right-button branch on the TouchArea");
    let branch = &inspector_src[down_pos..];
    let show_pos = branch
        .find("comp-ctx.show(")
        .expect("the right-click branch must show comp-ctx");
    assert!(
        branch[..show_pos].contains("Tooltips.tooltip-text = \"\";"),
        "the right-click branch must clear the overlay tooltip before comp-ctx.show()"
    );
}

/// INVARIANT: every popup that hosts a search FlatField must park focus on the
/// host window's root scope (`EditorBridge.focus-window-root()`) before
/// `show()`. Slint's PopupWindow has no `closed` callback, so a popup closed by
/// click-outside or Escape cannot run a teardown hook; instead Slint restores
/// focus to whatever the parent window held when the popup opened. Parking the
/// root scope there means EVERY close path restores focus to the root, whose
/// `changed has-focus` clears `text-input-focused` and unwedges the window.
/// Drop the call from a search popup and a row-chosen close would clear focus
/// fine, but Escape / click-outside would latch the gate and wedge focus.
#[test]
fn popup_search_fields_park_root_focus_before_show() {
    let inspector_src = include_str!("../../ui/panels/inspector.slint");

    // Each search popup's `.show()` call: the enclosing handler — from the
    // `=> {` that opens it back to the `.show()` — must park root focus first.
    let show_calls = [
        ("reference picker", "picker.show();"),
        ("component picker", "component-picker.show();"),
    ];
    for (label, show_call) in show_calls {
        let show_pos = inspector_src
            .find(show_call)
            .unwrap_or_else(|| panic!("{label}: `{show_call}` not found"));
        // The handler body is everything between the `=> {` that opens this
        // handler (the last one before the show call) and the show call.
        let handler_start = inspector_src[..show_pos]
            .rfind("=> {")
            .unwrap_or_else(|| panic!("{label}: no enclosing handler before `{show_call}`"));
        let handler = &inspector_src[handler_start..show_pos];
        assert!(
            handler.contains("EditorBridge.focus-window-root()"),
            "{label} must call EditorBridge.focus-window-root() before {show_call} \
                 so the popup's search field unwedges focus on every close path"
        );
    }
}

/// INVARIANT: every refresh funnel that can swap the inspector to a different
/// target must call `park_text_focus_before_target_change` before its sinks
/// run. Same-length inspector refreshes reuse the row delegates in place (so
/// a focused field survives the swap with its typed text and `user-edited`
/// flag), wedging the shared `text-input-focused` gate and leaving a phantom
/// caret in whatever row lands at that position (live-found on browser-quest:
/// an asset's "axe" kind string offered to a node's Sort Layer). The park
/// blurs the field at the swap and re-arms the shortcut roots. It does NOT by
/// itself decide where the in-flight edit goes — `changed has-focus` runs
/// deferred, after the sinks — which is why the blur commit is additionally
/// identity-stamped (see `blur_commits_are_identity_stamped`).
#[test]
fn refresh_funnels_park_text_focus_before_target_swaps() {
    let surface_sync_src = include_str!("surface_sync.rs");
    let fn_body = |name: &str| {
        let start = surface_sync_src
            .find(name)
            .unwrap_or_else(|| panic!("`{name}` not found in app/surface_sync.rs"));
        let len = surface_sync_src[start..]
            .find("\n}\n")
            .unwrap_or_else(|| panic!("`{name}`: no top-level closing brace"));
        &surface_sync_src[start..start + len]
    };
    for funnel in ["fn sync_all_surfaces(", "fn sync_hints_surfaces("] {
        let body = fn_body(funnel);
        let park_pos = body.find("park_text_focus_before_target_change(window, snapshot)");
        let sink_pos = body.find("THUMBS.with");
        match (park_pos, sink_pos) {
            (Some(park), Some(sink)) => assert!(
                park < sink,
                "{funnel} must park text focus BEFORE its sinks swap the rows"
            ),
            _ => panic!(
                "{funnel} must call park_text_focus_before_target_change(window, snapshot) \
                     ahead of its THUMBS sink sync"
            ),
        }
    }
    // The park itself: gate on the shared focus flag, fire only when the
    // target identity (id or type) actually changes, and give every window's
    // root scope its focus so the owning window's field blurs.
    let park = fn_body("fn park_text_focus_before_target_change(");
    for needle in [
        "get_text_input_focused()",
        "get_inspector_target_id()",
        "get_inspector_target_type()",
        "window.invoke_give_root_focus()",
        "floating.invoke_give_root_focus()",
    ] {
        assert!(
            park.contains(needle),
            "park_text_focus_before_target_change must use `{needle}`"
        );
    }
}

/// INVARIANT: blur commits must be identity-guarded. `changed has-focus` runs
/// deferred in the event loop, so by the time a parked field's blur callback
/// fires, the sinks have already swapped the bridge target and the reused row
/// delegates under it — every live property names the NEW target. The only
/// state from typing time is what the field captured synchronously in its
/// `edited` handler: `typed-stamp`. A blur commit whose live `commit-stamp`
/// no longer matches that capture is dropped (live-found on browser-quest:
/// with axe.power equal to bluesword.power, an in-flight axe edit landed in
/// bluesword — the equal value suppressed the `changed text` re-seed that
/// otherwise masks the race).
#[test]
fn blur_commits_are_identity_stamped() {
    let widgets_src = include_str!("../../ui/widgets.slint");
    let inspector_src = include_str!("../../ui/panels/inspector.slint");
    let assets_src = include_str!("../../ui/panels/assets.slint");
    let hierarchy_src = include_str!("../../ui/panels/hierarchy.slint");

    // Both text widgets capture the stamp at typing time and gate the blur
    // commit on it still matching.
    for (label, src) in [("FlatField", widgets_src), ("ChannelField", inspector_src)] {
        assert!(
            src.contains("root.typed-stamp = root.commit-stamp"),
            "{label} must capture commit-stamp synchronously in `edited`"
        );
        assert!(
            src.contains("root.typed-stamp == root.commit-stamp"),
            "{label} must gate its blur commit on the captured stamp"
        );
    }

    // Every inspector value row binds the shared row identity; the header
    // rename, assets selection strip, and hierarchy inline rename bind the
    // identity their commit handlers resolve at commit time.
    assert!(
        inspector_src.contains("property <string> row-stamp"),
        "FieldEditorRow must define the shared row identity stamp"
    );
    assert!(
        inspector_src
            .matches("commit-stamp: root.row-stamp;")
            .count()
            >= 15,
        "every FieldEditorRow text/channel/color widget must bind commit-stamp \
             (1 text + 13 channels + 1 color)"
    );
    assert!(
        inspector_src.contains("commit-stamp: EditorBridge.inspector-target-id"),
        "the inspector header rename field must stamp the inspector target"
    );
    assert_eq!(
        assets_src
            .matches("commit-stamp: EditorBridge.selected-asset-path;")
            .count(),
        2,
        "the assets selection strip name+labels fields must stamp the selected asset"
    );
    assert!(
        hierarchy_src.contains("commit-stamp: EditorBridge.inspector-target-id"),
        "the hierarchy inline-rename field must stamp the rename target"
    );
}

/// INVARIANT: hierarchy rows carry NO per-row active toggle. Enable/disable now
/// lives solely on the inspector header checkbox (the same undoable
/// `set-node-active` path), so this asserts the row drops the widget while the
/// inspector keeps the feature.
#[test]
fn hierarchy_rows_have_no_active_toggle() {
    let hierarchy_src = include_str!("../../ui/panels/hierarchy.slint");
    let inspector_src = include_str!("../../ui/panels/inspector.slint");

    // No per-row toggle: the row neither instantiates a MonoCheck nor wires the
    // node-active callback from a row delegate.
    assert!(
        !hierarchy_src.contains("MonoCheck"),
        "hierarchy rows must not host a per-row active-toggle MonoCheck"
    );
    assert!(
        !hierarchy_src.contains("set-node-active"),
        "the hierarchy row must not wire set-node-active; enable/disable lives \
             on the inspector header"
    );

    // Enable/disable is not lost: the inspector header checkbox still drives the
    // same undoable set-node-active path.
    assert!(
        inspector_src
            .contains("EditorBridge.set-node-active(EditorBridge.inspector-target-id, value)"),
        "the inspector header checkbox must keep driving set-node-active so node \
             enable/disable survives removing the row toggle"
    );
}

#[test]
fn node_asset_inspector_actions_are_not_ui_package_owned() {
    let app_src = include_str!("../app.rs");
    let floating_forwarders_src = include_str!("floating_forwarders.rs");
    let inspector_actions_src = include_str!("inspector_actions.rs");
    let node_asset_actions_src = include_str!("inspector_node_asset_actions.rs");
    let ui_actions_src = include_str!("inspector_ui_actions.rs");

    assert!(
        app_src.contains("mod inspector_node_asset_actions;")
            && !app_src.contains(
                "#[cfg(feature = \"editor-package-acacia-ui\")]\nmod inspector_node_asset_actions;"
            ),
        "Node asset inspector actions must be available without the UI package"
    );
    assert!(
        inspector_actions_src.contains("wire_node_asset_inspector_actions(window, host);"),
        "main inspector wiring must register Node asset edit actions unconditionally"
    );
    assert!(
        node_asset_actions_src.contains("on_edit_node_asset_field")
            && node_asset_actions_src.contains("set_node_asset_node_field"),
        "Node asset edit callback must live in the Node asset inspector action module"
    );
    assert!(
        !ui_actions_src.contains("on_edit_node_asset_field")
            && !ui_actions_src.contains("set_node_asset_node_field"),
        "UI inspector actions must not own package-neutral Node asset editing"
    );
    assert!(
        floating_forwarders_src.contains("forward4!(\n        on_edit_node_asset_field")
            && !floating_forwarders_src.contains(
                "#[cfg(feature = \"editor-package-acacia-ui\")]\n    forward4!(\n        on_edit_node_asset_field"
            ),
        "floating Node asset edit forwarding must remain package-neutral"
    );
    for callback in [
        "on_select_ui_element",
        "on_edit_ui_element_field",
        "on_edit_css_stylesheet_field",
        "on_insert_ui_template",
        "on_prepare_ui_document_authoring",
        "on_toggle_ui_document_section",
        "on_create_ui_document",
    ] {
        let gated = format!("#[cfg(feature = \"editor-package-acacia-ui\")]\n    forward");
        let callback_index = floating_forwarders_src
            .find(callback)
            .unwrap_or_else(|| panic!("floating forwarders must mention `{callback}`"));
        let prefix_start = callback_index.saturating_sub(80);
        assert!(
            floating_forwarders_src[prefix_start..callback_index].contains(gated.as_str()),
            "floating forwarder `{callback}` must be UI-package gated"
        );
    }
}

#[test]
fn reference_picker_actions_are_split_from_inspector_mutations() {
    let app_src = include_str!("../app.rs");
    let inspector_actions_src = include_str!("inspector_actions.rs");
    let reference_actions_src = include_str!("inspector_reference_actions.rs");

    assert!(
        app_src.contains("mod inspector_reference_actions;"),
        "reference picker actions must have a focused app module"
    );
    assert!(
        inspector_actions_src.contains("wire_reference_picker_actions(window, host);"),
        "main inspector wiring must delegate reference picker callbacks"
    );
    for callback in [
        "on_reference_picker_opened",
        "on_reference_filter_changed",
        "on_reference_toggle_folder",
    ] {
        assert!(
            reference_actions_src.contains(callback),
            "reference picker module must own `{callback}`"
        );
        assert!(
            !inspector_actions_src.contains(callback),
            "generic inspector action module must not own `{callback}`"
        );
    }
}

#[test]
fn serialized_reference_type_picker_commits_exact_type_id_for_script_or_component() {
    let inspector = include_str!("../../ui/panels/inspector.slint");
    assert!(inspector.contains("root.item.option-values[index]"));
    assert!(inspector.contains("EditorBridge.edit-reference-type("));
    assert!(inspector.contains("root.item.script"));

    let fields = include_str!("inspector_actions/fields.rs");
    assert!(fields.contains("bridge.on_edit_reference_type"));
    assert!(fields.contains("service.set_node_script_reference_type("));
    assert!(fields.contains("service.set_node_component_reference_type("));
    assert!(fields.contains("(type_id != 0).then_some(type_id)"));
}

#[test]
fn layer_mask_actions_are_split_from_inspector_mutations() {
    let app_src = include_str!("../app.rs");
    let inspector_actions_src = include_str!("inspector_actions.rs");
    let layer_mask_actions_src = include_str!("inspector_layer_mask_actions.rs");

    assert!(
        app_src.contains("mod inspector_layer_mask_actions;"),
        "layer-mask actions must have a focused app module"
    );
    assert!(
        inspector_actions_src.contains("wire_layer_mask_actions(window, host, playing);"),
        "main inspector wiring must delegate layer-mask callbacks"
    );
    for callback in ["on_layer_mask_bit_set", "on_edit_layer_mask_bit"] {
        assert!(
            layer_mask_actions_src.contains(callback),
            "layer-mask module must own `{callback}`"
        );
        assert!(
            !inspector_actions_src.contains(callback),
            "generic inspector action module must not own `{callback}`"
        );
    }
}

#[test]
fn component_inspector_actions_are_split_from_generic_inspector_wiring() {
    let app_src = include_str!("../app.rs");
    let inspector_actions_src = include_str!("inspector_actions.rs");
    let component_actions_src = include_str!("inspector_component_actions.rs");

    assert!(
        app_src.contains("mod inspector_component_actions;"),
        "component inspector actions must have a focused app module"
    );
    assert!(
        inspector_actions_src.contains("wire_component_inspector_actions(window, host);"),
        "main inspector wiring must delegate component mutation callbacks"
    );
    for callback in [
        "on_attach_component",
        "on_detach_script",
        "on_remove_component",
        "on_reset_component",
        "on_set_script_enabled",
    ] {
        assert!(
            component_actions_src.contains(callback),
            "component inspector action module must own `{callback}`"
        );
        assert!(
            !inspector_actions_src.contains(callback),
            "generic inspector action module must not own `{callback}`"
        );
    }
}

#[test]
fn inspector_actions_are_split_by_domain() {
    let coordinator_src = include_str!("inspector_actions.rs");
    let fields_src = include_str!("inspector_actions/fields.rs");
    let view_src = include_str!("inspector_actions/view.rs");
    let overrides_src = include_str!("inspector_actions/overrides.rs");
    let reparent_src = include_str!("inspector_actions/reparent.rs");

    for delegate in [
        "fields::wire_inspector_field_actions(window, host, play_backend, playing);",
        "view::wire_inspector_view_actions(window, host);",
        "overrides::wire_instance_override_actions(window, host);",
        "reparent::wire_inspector_reparent_actions(window, host);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "inspector action coordinator must delegate `{delegate}`"
        );
    }

    for callback in [
        "on_rename_node",
        "on_edit_transform_field",
        "on_edit_component_field",
        "on_edit_array",
        "on_edit_script_field",
        "on_edit_asset_field",
        "on_edit_project_setting",
    ] {
        assert!(
            fields_src.contains(callback),
            "inspector field module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "inspector action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_set_inspector_locked",
        "on_set_inspector_debug",
        "on_component_filter_changed",
        "on_toggle_section_fold",
        "on_set_all_sections_folded",
    ] {
        assert!(
            view_src.contains(callback),
            "inspector view module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "inspector action coordinator must not own `{callback}`"
        );
    }

    for callback in ["on_revert_field", "on_revert_all"] {
        assert!(
            overrides_src.contains(callback),
            "inspector overrides module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "inspector action coordinator must not own `{callback}`"
        );
    }

    for callback in ["on_mark_reparent_source", "on_move_into_selected"] {
        assert!(
            reparent_src.contains(callback),
            "inspector reparent module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "inspector action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn build_actions_are_split_by_domain() {
    let coordinator_src = include_str!("build_actions.rs");
    let window_src = include_str!("build_actions/window.rs");
    let platform_src = include_str!("build_actions/platform.rs");
    let tasks_src = include_str!("build_actions/tasks.rs");

    for delegate in [
        "window::wire_build_window_actions(window, project_root, dock);",
        "platform::wire_platform_build_actions(",
        "tasks::wire_build_task_actions(window, host, active_build, build_tx);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "build action coordinator must delegate `{delegate}`"
        );
    }

    for callback in ["on_open_build_window", "on_set_build_target"] {
        assert!(
            window_src.contains(callback),
            "build window module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "build action coordinator must not own `{callback}`"
        );
    }

    assert!(
        platform_src.contains("on_start_build"),
        "platform build module must own `on_start_build`"
    );
    assert!(
        !coordinator_src.contains("on_start_build"),
        "build action coordinator must not own `on_start_build`"
    );

    for callback in [
        "on_build_scripts",
        "on_cancel_job",
        "on_clear_finished_jobs",
    ] {
        assert!(
            tasks_src.contains(callback),
            "build task module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "build action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn dock_actions_are_split_by_domain() {
    let coordinator_src = include_str!("dock_actions.rs");
    let layout_src = include_str!("dock_actions/layout.rs");
    let panels_src = include_str!("dock_actions/panels.rs");
    let drag_src = include_str!("dock_actions/drag.rs");

    for delegate in [
        "layout::wire_dock_layout_actions(window, dock, host, viewport_frame_requests);",
        "panels::wire_dock_panel_actions(window, dock, host, managed_editor);",
        "drag::wire_panel_drag_actions(window, dock, host);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "dock action coordinator must delegate `{delegate}`"
        );
    }

    for callback in [
        "on_dock_area_resized",
        "on_dock_area_origin",
        "on_select_tab",
        "on_drag_splitter",
        "on_reset_layout",
        "on_save_layout",
    ] {
        assert!(
            layout_src.contains(callback),
            "dock layout module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "dock action coordinator must not own `{callback}`"
        );
    }

    for callback in ["on_toggle_panel", "on_drop_panel", "on_dock_floating_panel"] {
        assert!(
            panels_src.contains(callback),
            "dock panel module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "dock action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_panel_drag_started",
        "on_panel_drag_moved",
        "on_panel_drag_dropped",
    ] {
        assert!(
            drag_src.contains(callback),
            "dock drag module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "dock action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn play_actions_are_split_by_domain() {
    let coordinator_src = include_str!("play_actions.rs");
    let session_src = include_str!("play_actions/session.rs");
    let control_src = include_str!("play_actions/control.rs");

    for delegate in [
        "session::wire_play_session_actions(",
        "control::wire_play_control_actions(",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "play action coordinator must delegate `{delegate}`"
        );
    }

    for callback in ["on_enter_play", "on_exit_play"] {
        assert!(
            session_src.contains(callback),
            "play session module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "play action coordinator must not own `{callback}`"
        );
    }

    for callback in ["on_pause_play", "on_step_frame"] {
        assert!(
            control_src.contains(callback),
            "play control module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "play action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn animation_and_timeline_actions_are_package_split() {
    let app_src = include_str!("../app.rs");
    let action_registry_src = include_str!("action_registry.rs");
    let animation_actions_src = include_str!("animation_actions.rs");
    let timeline_actions_src = include_str!("timeline_actions.rs");
    let timeline_create_src = include_str!("timeline_actions/create.rs");
    let timeline_edit_src = include_str!("timeline_actions/edit.rs");
    let timeline_scrub_src = include_str!("timeline_actions/scrub.rs");
    let floating_forwarders_src = include_str!("floating_forwarders.rs");
    let timeline_domain_src = format!(
        "{timeline_actions_src}{timeline_create_src}{timeline_edit_src}{timeline_scrub_src}"
    );

    assert!(
        app_src.contains(
            "#[cfg(feature = \"editor-package-acacia-animation\")]\nmod animation_actions;"
        ) && app_src.contains(
            "#[cfg(feature = \"editor-package-acacia-timeline\")]\nmod timeline_actions;"
        ),
        "Animation and Timeline action modules must be compiled by their package features"
    );
    assert!(
        action_registry_src.contains("#[cfg(feature = \"editor-package-acacia-animation\")]\nuse super::animation_actions::wire_animation_actions;")
            && action_registry_src.contains("#[cfg(feature = \"editor-package-acacia-animation\")]\n    wire_animation_actions(window, host);")
            && action_registry_src.contains("#[cfg(feature = \"editor-package-acacia-timeline\")]\nuse super::timeline_actions::wire_timeline_actions;")
            && action_registry_src.contains("#[cfg(feature = \"editor-package-acacia-timeline\")]\n    wire_timeline_actions(window, host);"),
        "action registry must wire Animation and Timeline callbacks under separate package features"
    );
    for token in [
        "on_create_animation_clip",
        "on_animation_set_sample_rate",
        "on_animation_set_key_duration",
    ] {
        assert!(
            animation_actions_src.contains(token),
            "Animation action module must own `{token}`"
        );
        assert!(
            !timeline_domain_src.contains(token),
            "Timeline action module must not own Animation callback `{token}`"
        );
    }
    assert!(
        timeline_create_src.contains("on_create_timeline")
            && timeline_edit_src.contains("on_timeline_add_track")
            && timeline_scrub_src.contains("on_timeline_scrub"),
        "Timeline action module must own Timeline asset and scrub callbacks"
    );
    for (feature, callback) in [
        (
            "editor-package-acacia-animation",
            "on_animation_set_sample_rate",
        ),
        (
            "editor-package-acacia-animation",
            "on_animation_set_key_duration",
        ),
        (
            "editor-package-acacia-animation",
            "on_create_animation_clip",
        ),
        ("editor-package-acacia-timeline", "on_create_timeline"),
    ] {
        let callback_index = floating_forwarders_src
            .find(callback)
            .unwrap_or_else(|| panic!("floating forwarders must mention `{callback}`"));
        let prefix_start = callback_index.saturating_sub(90);
        assert!(
            floating_forwarders_src[prefix_start..callback_index]
                .contains(&format!("#[cfg(feature = \"{feature}\")]")),
            "floating forwarder `{callback}` must be gated by `{feature}`"
        );
    }
}

#[test]
fn timeline_actions_are_split_by_domain() {
    let coordinator_src = include_str!("timeline_actions.rs");
    let create_src = include_str!("timeline_actions/create.rs");
    let edit_src = include_str!("timeline_actions/edit.rs");
    let scrub_src = include_str!("timeline_actions/scrub.rs");

    for delegate in [
        "create::wire_timeline_create_actions(window, host);",
        "edit::wire_timeline_edit_actions(window, host);",
        "scrub::wire_timeline_scrub_actions(window, host);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "timeline action coordinator must delegate `{delegate}`"
        );
    }

    assert!(
        create_src.contains("on_create_timeline"),
        "timeline create module must own `on_create_timeline`"
    );
    assert!(
        !coordinator_src.contains("on_create_timeline"),
        "timeline action coordinator must not own `on_create_timeline`"
    );

    for callback in [
        "on_timeline_add_track",
        "on_timeline_add_clip",
        "on_timeline_remove_clip",
        "on_timeline_move_clip",
        "on_timeline_trim_clip",
    ] {
        assert!(
            edit_src.contains(callback),
            "timeline edit module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "timeline action coordinator must not own `{callback}`"
        );
    }

    for callback in ["on_timeline_scrub", "on_timeline_scrub_end"] {
        assert!(
            scrub_src.contains(callback),
            "timeline scrub module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "timeline action coordinator must not own `{callback}`"
        );
    }
}

/// The editor has one live-world hierarchy and one asset-local structure
/// surface. Asset Structure owns opened Node assets, UI documents, and CSS
/// stylesheets, so the old split Node/UI hierarchy panel ids must not return.
#[test]
fn authoring_hierarchies_use_world_and_asset_structure_surfaces() {
    let registry_src = include_str!("../dock/registry.rs");
    let region_src = include_str!("../../ui/dock/region.slint");
    let bridge_src = include_str!("../../ui/bridge.slint");
    let hierarchy_src = include_str!("../../ui/panels/hierarchy.slint");
    let main_ui_src = include_str!("../../ui/main.slint");
    let sinks_src = include_str!("../dock/sinks.rs");
    let hierarchy_sink_src = include_str!("../dock/sinks/hierarchy.rs");
    let asset_structure_sink_src = include_str!("../dock/sinks/asset_structure.rs");
    let node_asset_sink_src = include_str!("../dock/sinks/asset_structure/node_asset.rs");
    let ui_document_asset_sink_src = include_str!("../dock/sinks/asset_structure/ui_document.rs");
    let css_stylesheet_asset_sink_src =
        include_str!("../dock/sinks/asset_structure/css_stylesheet.rs");

    for (id, title, component, rows) in [
        (
            "world-hierarchy",
            "World Hierarchy",
            "WorldHierarchyPanel",
            "world-hierarchy-rows",
        ),
        (
            "asset-structure",
            "Asset Structure",
            "AssetStructurePanel",
            "asset-structure-rows",
        ),
    ] {
        assert!(
            registry_src.contains(&format!("title: \"{title}\"")),
            "dock registry must expose the `{title}` title"
        );
        assert!(
            region_src.contains(&format!("if panel-id == \"{id}\": {component}")),
            "PanelBody must dispatch `{id}` to `{component}`"
        );
        assert!(
            bridge_src.contains(rows),
            "EditorBridge must keep separate `{rows}` state"
        );
    }

    assert!(
        hierarchy_src.contains("export component AssetStructurePanel inherits Rectangle"),
        "Asset Structure must be the single asset-local authoring surface"
    );
    assert!(
        hierarchy_src.contains("title: \"World\";")
            && hierarchy_src.contains("title: \"Asset Structure\";")
            && hierarchy_src.contains("EditorBridge.asset-structure-kind + \" | \""),
        "hierarchy scope headers must visibly distinguish live world nodes from opened asset structure"
    );
    assert!(
        hierarchy_src.contains("placeholder: \"Filter Asset Structure\";"),
        "Asset Structure filter must use the exact panel name"
    );
    assert!(
        sinks_src.contains("set_world_hierarchy(&bridge, snapshot);")
            && sinks_src.contains("set_asset_structure(&bridge, snapshot);")
            && hierarchy_sink_src.contains("fn set_world_hierarchy")
            && asset_structure_sink_src.contains("fn set_asset_structure")
            && node_asset_sink_src.contains("fn set_node_asset_structure")
            && ui_document_asset_sink_src.contains("fn set_ui_document_structure")
            && css_stylesheet_asset_sink_src.contains("fn set_css_stylesheet_structure"),
        "sink code must keep one world builder and one typed Asset Structure dispatcher"
    );
    assert!(
        !registry_src.contains("node-hierarchy")
            && !registry_src.contains("ui-hierarchy")
            && !region_src.contains("NodeHierarchyPanel")
            && !region_src.contains("UiHierarchyPanel")
            && !bridge_src.contains("node-hierarchy-rows")
            && !bridge_src.contains("ui-hierarchy-rows"),
        "old split Node/UI hierarchy panels must not remain as hidden compatibility surfaces"
    );
    assert!(
        !registry_src.contains("UI Node") && !hierarchy_src.contains("UI Node"),
        "UI must remain General-node authoring, not a fourth node dimension"
    );
    for src in [main_ui_src, region_src, hierarchy_src] {
        assert!(
            src.contains("for entry in EditorBridge.node-create-menu-entries: MenuItem")
                && src.contains("EditorBridge.create-node-preset(entry.id);"),
            "node creation menus must be driven by managed node declaration entries"
        );
        assert!(
            !src.contains("title: \"UI Node\";"),
            "node creation menus must not expose UI as a node dimension"
        );
    }
}

#[test]
fn viewport_is_world_only_and_asset_preview_owns_asset_scope() {
    let bridge_src = include_str!("../../ui/bridge.slint");
    let region_src = include_str!("../../ui/dock/region.slint");
    let hierarchy_src = include_str!("../../ui/panels/hierarchy.slint");
    let viewport_src = include_str!("../../ui/panels/viewport.slint");
    let asset_preview_src = include_str!("../../ui/panels/asset_preview.slint");
    let floating_forwarders_src = include_str!("floating_forwarders.rs");
    let asset_structure_actions_src = include_str!("asset_structure_actions.rs");
    let viewport_preview_src = include_str!("viewport_preview.rs");
    let viewport_input_src = include_str!("viewport_input.rs");
    let viewport_surfaces_src = include_str!("viewport_surfaces.rs");
    let sinks_src = include_str!("../dock/sinks.rs");
    let preview_sink_src = include_str!("../dock/sinks/preview.rs");

    for token in [
        "viewport-context-kind",
        "viewport-context-label",
        "viewport-context-detail",
        "viewport-context-message",
        "viewport-context-has-preview",
        "callback set-viewport-context(string)",
        "viewport-view-mode",
        "callback set-viewport-view-mode(int)",
    ] {
        assert!(
            bridge_src.contains(token),
            "EditorBridge must expose `{token}` for explicit Viewport authoring context"
        );
    }
    assert!(
        region_src.contains("tab.panel-id == \"world-hierarchy\"")
            && region_src.contains("set-viewport-context(\"world\")"),
        "selecting World Hierarchy may keep the world Viewport explicit"
    );
    assert!(
        !region_src.contains("set-viewport-context(\"asset\")")
            && !hierarchy_src.contains("EditorBridge.set-viewport-context(\"asset\")"),
        "Asset Structure must not silently switch the main Viewport into asset mode"
    );
    assert!(
        viewport_src.contains("property <bool> world-context")
            && viewport_src.contains("source: EditorBridge.viewport-frame")
            && viewport_src.contains("if root.world-context: Rectangle")
            && viewport_src.contains("enabled: root.world-context && EditorBridge.has-selection"),
        "ViewportPanel must remain the world authoring surface with world input/actions"
    );
    assert!(
        viewport_src.contains("EditorBridge.set-viewport-view-mode(0)")
            && viewport_src.contains("EditorBridge.set-viewport-view-mode(1)")
            && viewport_src.contains("active: EditorBridge.viewport-view-mode == 0")
            && viewport_src.contains("active: EditorBridge.viewport-view-mode == 1")
            && viewport_src.contains("icon: Icons.cube")
            && viewport_src.contains("icon: Icons.grid")
            && viewport_input_src.contains("on_set_viewport_view_mode")
            && viewport_input_src.contains("ViewportViewMode::from_index"),
        "Viewport must expose an explicit 3D/2D authoring view switch wired to the renderer"
    );
    assert!(
        asset_preview_src.contains("source: EditorBridge.asset-preview-frame")
            && asset_preview_src.contains("EditorBridge.asset-preview-has-preview")
            && asset_preview_src.contains("EditorBridge.asset-preview-label")
            && asset_preview_src.contains("EditorBridge.asset-preview-detail"),
        "AssetPreviewPanel must own asset-local preview frame and status"
    );
    for token in [
        "asset-preview-frame",
        "asset-preview-px-width",
        "asset-preview-px-height",
        "asset-preview-label",
        "asset-preview-detail",
        "asset-preview-message",
        "asset-preview-has-preview",
        "asset-preview-ui-document",
        "asset-preview-ui-mode",
        "set-asset-preview-ui-mode",
    ] {
        assert!(
            bridge_src.contains(token),
            "EditorBridge must expose `{token}` for Asset Preview"
        );
    }
    assert!(
        asset_preview_src.contains("EditorBridge.asset-preview-ui-document")
            && asset_preview_src.contains("EditorBridge.set-asset-preview-ui-mode(0)")
            && asset_preview_src.contains("EditorBridge.set-asset-preview-ui-mode(1)")
            && asset_preview_src.contains("EditorBridge.set-asset-preview-ui-mode(2)")
            && asset_preview_src.contains("EditorBridge.set-asset-preview-ui-mode(3)")
            && asset_structure_actions_src.contains("on_set_asset_preview_ui_mode")
            && viewport_preview_src.contains("get_asset_preview_ui_mode"),
        "UIDocument Asset Preview must expose explicit document/overlay/camera/world modes"
    );
    assert!(
        region_src.contains("if panel-id == \"asset-preview\": AssetPreviewPanel"),
        "PanelBody must dispatch the Asset Preview panel"
    );
    assert!(
        !viewport_src.contains("EditorBridge.asset-preview-frame"),
        "ViewportPanel must not consume Asset Preview frame state"
    );
    for token in [
        "viewport-target-profiles",
        "viewport-target-profile-index",
        "set-viewport-target-profile",
        "EditorBridge.viewport-target-profiles",
    ] {
        assert!(
            !bridge_src.contains(token) && !viewport_src.contains(token),
            "Viewport must not expose render-target sizing controls; Game View owns preview sizing"
        );
    }
    assert!(
        viewport_surfaces_src.contains("fn is_known_viewport_context_kind")
            && viewport_surfaces_src.contains("kind == \"world\"")
            && viewport_surfaces_src.contains("sync_hierarchies_surfaces(window, &snapshot);")
            && floating_forwarders_src.contains("forward1!(on_set_viewport_context"),
        "Viewport surface helpers must validate the world-only context and rebuild hierarchy targets"
    );
    assert!(
        sinks_src.contains("mod preview")
            && preview_sink_src.contains("fn set_viewport_context")
            && preview_sink_src.contains("fn world_viewport_context")
            && preview_sink_src.contains("fn set_asset_preview_context")
            && preview_sink_src.contains("fn asset_preview_context"),
        "sink layer must publish world Viewport labels and separate Asset Preview labels"
    );
}

#[test]
fn game_view_input_is_split_from_world_viewport_input() {
    let app_src = include_str!("../app.rs");
    let viewport_input_src = include_str!("viewport_input.rs");
    let game_view_input_src = include_str!("game_view_input.rs");

    assert!(
        app_src.contains("mod game_view_input;"),
        "Game View input forwarding must have a focused app module"
    );
    assert!(
        viewport_input_src.contains("wire_game_view_input(window, input, playing, play_backend);"),
        "world viewport input wiring must delegate Game View input forwarding"
    );
    for callback in [
        "on_game_view_pointer",
        "on_game_view_moved",
        "on_game_view_key",
    ] {
        assert!(
            game_view_input_src.contains(callback),
            "Game View input module must own `{callback}`"
        );
        assert!(
            !viewport_input_src.contains(callback),
            "world viewport input module must not own `{callback}`"
        );
    }
}

#[test]
fn asset_structure_actions_are_split_from_world_hierarchy_actions() {
    let app_src = include_str!("../app.rs");
    let world_actions_src = include_str!("world_actions.rs");
    let asset_structure_actions_src = include_str!("asset_structure_actions.rs");

    assert!(
        app_src.contains("mod asset_structure_actions;"),
        "Asset Structure callbacks must have a focused app module"
    );
    assert!(
        world_actions_src
            .contains("wire_asset_structure_actions(window, host, asset_preview_frame_requests);"),
        "world action wiring must delegate Asset Structure callbacks"
    );
    for callback in [
        "on_asset_structure_filter_changed",
        "on_toggle_asset_structure_expand",
        "on_select_asset_structure_row",
        "on_set_asset_preview_ui_mode",
    ] {
        assert!(
            asset_structure_actions_src.contains(callback),
            "Asset Structure action module must own `{callback}`"
        );
        assert!(
            !world_actions_src.contains(callback),
            "world hierarchy action module must not own `{callback}`"
        );
    }
}

#[test]
fn world_actions_are_split_by_domain() {
    let coordinator_src = include_str!("world_actions.rs");
    let context_src = include_str!("world_actions/context.rs");
    let hierarchy_src = include_str!("world_actions/hierarchy.rs");
    let nodes_src = include_str!("world_actions/nodes.rs");

    for delegate in [
        "context::wire_world_context_actions(window, host, viewport_frame_requests);",
        "nodes::wire_world_node_actions(window, host, play_backend, managed_editor);",
        "hierarchy::wire_world_hierarchy_actions(window, host);",
        "wire_asset_structure_actions(window, host, asset_preview_frame_requests);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "world action coordinator must delegate `{delegate}`"
        );
    }

    for callback in ["on_run_managed_command", "on_set_viewport_context"] {
        assert!(
            context_src.contains(callback),
            "world context module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "world action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_select_node",
        "on_select_node_at",
        "on_toggle_expand",
        "on_drop_node",
        "on_world_hierarchy_filter_changed",
    ] {
        assert!(
            hierarchy_src.contains(callback),
            "world hierarchy module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "world action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_create_node_preset",
        "on_duplicate_node",
        "on_save_node_asset",
        "on_apply_node_asset",
        "on_unpack_node_instance",
        "on_delete_node",
        "on_set_node_active",
    ] {
        assert!(
            nodes_src.contains(callback),
            "world node module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "world action coordinator must not own `{callback}`"
        );
    }
}

#[test]
fn asset_preview_context_has_real_preview_paths() {
    let app_src = include_str!("../app.rs");
    let app_state_src = include_str!("app_state.rs");
    let bootstrap_src = include_str!("bootstrap.rs");
    let render_timer_src = include_str!("render_timer.rs");
    let preview_src = include_str!("viewport_preview.rs");
    let viewport_startup_src = include_str!("viewport_startup.rs");
    let viewport_surfaces_src = include_str!("viewport_surfaces.rs");
    let shell_src = format!(
        "{app_src}\n{app_state_src}\n{bootstrap_src}\n{render_timer_src}\n{preview_src}\n{viewport_startup_src}\n{viewport_surfaces_src}"
    );
    let sinks_src = include_str!("../dock/sinks.rs");
    for token in [
        "enum ViewportPreviewKey",
        "fn sync_authoring_viewport_preview",
        "fn sync_asset_preview",
        "asset_preview_renderer",
        "asset_preview_frame_requests",
        "fn sync_asset_preview_frame_surfaces",
        "fn asset_preview_target_asset",
        "fn asset_preview_world",
        "fn node_asset_preview_world",
        "fn ui_document_preview_surface_world",
        "fn ui_document_preview_world",
        "UiDocumentPreviewMode",
        "preview_mode",
    ] {
        assert!(
            shell_src.contains(token),
            "shell app source must keep `{token}` for isolated Node/UI Viewport rendering"
        );
    }
    assert!(
        !sinks_src.contains("preview is not implemented"),
        "Asset Preview context copy must not advertise an unimplemented Asset Structure preview"
    );
    assert!(
            shell_src.contains("get_asset_structure_selected_asset_id")
                && shell_src.contains("selected_asset_preview_asset(snapshot)")
                && !shell_src.contains(&["get_ui", "_hierarchy_selected_asset_id"].concat()),
            "Asset Preview must route through selected asset structure state, not old UI hierarchy state"
        );
}

#[test]
fn panel_body_fallback_excludes_every_known_panel() {
    let region_src = include_str!("../../ui/dock/region.slint");
    for (id, component) in [
        ("world-hierarchy", "WorldHierarchyPanel"),
        ("asset-structure", "AssetStructurePanel"),
        ("inspector", "InspectorPanel"),
        ("assets", "AssetsPanel"),
        ("log", "LogPanel"),
        ("debugger", "DebuggerPanel"),
        ("tasks", "TasksPanel"),
        ("profiler", "ProfilerPanel"),
        ("timeline", "TimelinePanel"),
        ("animation", "AnimationPanel"),
        ("viewport", "ViewportPanel"),
        ("asset-preview", "AssetPreviewPanel"),
        ("game-view", "GameViewPanel"),
    ] {
        assert!(
            region_src.contains(&format!("if panel-id == \"{id}\": {component}")),
            "PanelBody must dispatch `{id}` to `{component}`"
        );
        assert!(
            region_src.contains(&format!("panel-id != \"{id}\"")),
            "PanelBody fallback must not cover the known `{id}` panel"
        );
    }
}

/// `LogPanel` (toolbar, list, and detail pane together) is a single component
/// that `PanelBody` dispatches identically for a docked leaf and a torn-off
/// `FloatingPanelWindow` (both instantiate `PanelBody`, never a separate
/// stripped-down floating variant). A floated Log window dropping its
/// filters/command input (finding N2) would require a second, divergent Log
/// surface; this guards against one ever being introduced.
#[test]
fn floating_and_docked_log_panel_share_one_component() {
    let region_src = include_str!("../../ui/dock/region.slint");
    assert_eq!(
        region_src.matches("component LogPanel").count()
            + region_src.matches("import { LogPanel }").count(),
        1,
        "region.slint must import exactly one LogPanel component, not a docked/floating pair"
    );
    assert_eq!(
        region_src.matches("PanelBody {").count(),
        2,
        "exactly one docked-leaf PanelBody and one FloatingPanelWindow PanelBody \
             instantiation are expected; a divergent floating panel body would show \
             up as a third site"
    );
}

/// INVARIANT (finding N13): `FloatingPanelWindow` must be resizable, mirroring
/// `MainWindow`. A fixed `width:`/`height:` binding pins min == max, which makes
/// the winit backend report the window as non-resizable and drops the native
/// maximize control -- `preferred-width`/`preferred-height` (leaving min != max)
/// plus a `min-width`/`min-height` floor keeps the window able to grow.
#[test]
fn floating_panel_window_is_resizable() {
    let region_src = include_str!("../../ui/dock/region.slint");
    let start = region_src
        .find("export component FloatingPanelWindow")
        .expect("FloatingPanelWindow must exist");
    let end = region_src[start..]
        .find("\n\n")
        .map(|n| start + n)
        .unwrap_or(region_src.len());
    let header = &region_src[start..end];

    assert!(
        header.contains("preferred-width:") && header.contains("preferred-height:"),
        "the window root must set preferred-width/preferred-height, not a fixed size"
    );
    assert!(
        header.contains("min-width:") && header.contains("min-height:"),
        "the window root must set a min-width/min-height floor"
    );
    assert!(
        !header.contains("\n    width:") && !header.contains("\n    height:"),
        "the window root must not ALSO bind a fixed width:/height: (that would re-pin \
         min == max)"
    );
    assert!(
        !header.contains("max-width:") && !header.contains("max-height:"),
        "the window root must not cap max-width/max-height (that re-pins min == max and \
         makes it non-resizable again)"
    );
}

#[test]
fn ui_document_asset_preview_is_ui_package_gated() {
    let preview_src = include_str!("viewport_preview.rs");
    let app_src = include_str!("../app.rs");

    for token in [
        "#[cfg(feature = \"editor-package-acacia-ui\")]\npub(super) fn is_ui_document_preview_asset",
        "#[cfg(not(feature = \"editor-package-acacia-ui\"))]\npub(super) fn is_ui_document_preview_asset",
        "#[cfg(feature = \"editor-package-acacia-ui\")]\nfn ui_document_preview_surface_world",
        "#[cfg(feature = \"editor-package-acacia-ui\")]\n#[cfg_attr(not(test), allow(dead_code))]\npub(super) fn ui_document_preview_world",
        "#[cfg(feature = \"editor-package-acacia-ui\")]\n    UiDocument",
        "#[cfg(feature = \"editor-package-acacia-ui\")]\nuse super::{UiDocumentPreviewMode",
    ] {
        assert!(
            preview_src.contains(token),
            "viewport preview source must keep UI preview token `{token}` package-gated"
        );
    }
    assert!(
        app_src.contains("#[cfg(all(test, feature = \"editor-package-acacia-ui\"))]\nuse self::viewport_preview::ui_document_preview_world;"),
        "app tests must not import UIDocument preview builders without the UI package"
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn ui_document_preview_world_wraps_asset_in_explicit_screen_overlay_canvas() {
    let asset = AssetEntry::new(
        "e7ac48ca-a834-4c11-90e1-73cb2af7bc94",
        "HUD",
        "UIDocument",
        "ui/hud.html",
    );
    let world = ui_document_preview_world(&asset, UiDocumentPreviewMode::Overlay)
        .expect("valid preview world");
    assert_eq!(world.header.format_version, 1);
    assert_eq!(world.nodes.len(), 1);

    let node = &world.nodes[0];
    assert_eq!(node.dimension.as_deref(), Some("general"));
    assert!(node.transform_2d.is_none());
    assert!(node.transform_3d.is_none());

    let canvas = node
        .components
        .get("UICanvas")
        .and_then(toml::Value::as_table)
        .expect("UICanvas component");
    assert_eq!(
        canvas.get("Document").and_then(toml::Value::as_str),
        Some("e7ac48ca-a834-4c11-90e1-73cb2af7bc94")
    );
    assert_eq!(
        canvas.get("RenderMode").and_then(toml::Value::as_str),
        Some("ScreenSpaceOverlay")
    );
    assert_eq!(
        canvas.get("ScaleMode").and_then(toml::Value::as_str),
        Some("ScaleWithScreenSize")
    );
    assert_eq!(
        canvas.get("TargetWindow").and_then(toml::Value::as_integer),
        Some(0)
    );
    assert_eq!(
        canvas
            .get("ReferenceResolution")
            .and_then(toml::Value::as_array)
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        canvas.get("ScreenMatchMode").and_then(toml::Value::as_str),
        Some("MatchWidthOrHeight")
    );
    assert_eq!(
        canvas
            .get("MatchWidthOrHeight")
            .and_then(toml::Value::as_float),
        Some(0.5)
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn ui_document_preview_world_builds_camera_and_world_modes_with_required_refs() {
    let asset = AssetEntry::new(
        "e7ac48ca-a834-4c11-90e1-73cb2af7bc94",
        "HUD",
        "UIDocument",
        "ui/hud.html",
    );

    let camera_world = ui_document_preview_world(&asset, UiDocumentPreviewMode::Camera2D).unwrap();
    assert_eq!(camera_world.nodes.len(), 2);
    let camera = camera_world
        .nodes
        .iter()
        .find(|node| node.name == "UIPreviewCamera2D")
        .expect("synthetic camera node");
    assert_eq!(camera.dimension.as_deref(), Some("2d"));
    assert!(camera.components.contains_key("Camera2D"));
    let canvas = camera_world
        .nodes
        .iter()
        .find(|node| node.name == "UICanvasPreview")
        .expect("canvas node");
    let canvas_table = canvas
        .components
        .get("UICanvas")
        .and_then(toml::Value::as_table)
        .expect("UICanvas component");
    assert_eq!(
        canvas_table.get("RenderMode").and_then(toml::Value::as_str),
        Some("ScreenSpaceCamera")
    );
    assert_eq!(
        canvas_table
            .get("TargetCamera")
            .and_then(toml::Value::as_str),
        Some(camera.id.to_string().as_str())
    );

    let world_space = ui_document_preview_world(&asset, UiDocumentPreviewMode::World2D).unwrap();
    assert_eq!(world_space.nodes.len(), 3);
    assert!(
        world_space.nodes.iter().any(|node| {
            node.name == "UIPreviewCamera2D" && node.components.contains_key("Camera2D")
        }),
        "world-space asset preview should include a synthetic Camera2D view"
    );
    let placement = world_space
        .nodes
        .iter()
        .find(|node| node.name == "UIPreviewPlacement2D")
        .expect("synthetic placement node");
    assert_eq!(placement.dimension.as_deref(), Some("2d"));
    let canvas = world_space
        .nodes
        .iter()
        .find(|node| node.name == "UICanvasPreview")
        .expect("canvas node");
    let canvas_table = canvas
        .components
        .get("UICanvas")
        .and_then(toml::Value::as_table)
        .expect("UICanvas component");
    assert_eq!(
        canvas_table.get("RenderMode").and_then(toml::Value::as_str),
        Some("WorldSpace")
    );
    assert_eq!(
        canvas_table
            .get("WorldPlacement")
            .and_then(toml::Value::as_str),
        Some(placement.id.to_string().as_str())
    );
}

#[test]
fn ui_document_selection_preserves_asset_preview_content_and_transform() {
    let asset_preview_src = include_str!("../../ui/panels/asset_preview.slint");
    let viewport_preview_src = include_str!("viewport_preview.rs");

    let preview_key_line = asset_preview_src
        .lines()
        .find(|line| line.contains("property <string> preview-key:"))
        .expect("Asset Preview must declare its transform-reset content key");
    assert!(preview_key_line.contains("EditorBridge.selected-asset-path"));
    assert!(preview_key_line.contains("EditorBridge.asset-preview-label"));
    assert!(
        !preview_key_line.contains("asset-structure-selected-id"),
        "element selection must not reset Asset Preview zoom/pan"
    );

    let sync_start = viewport_preview_src
        .find("pub(super) fn sync_asset_preview(")
        .expect("asset preview sync must exist");
    let sync_end = viewport_preview_src[sync_start..]
        .find("pub(super) fn asset_preview_uses_runtime_surface")
        .expect("asset preview sync should end before runtime-surface helpers")
        + sync_start;
    let sync = &viewport_preview_src[sync_start..sync_end];
    let highlight_pos = sync
        .find("renderer.set_ui_selection_highlight(preview.ui_selection.clone());")
        .expect("element selection must update the live preview highlight");
    let cache_hit_pos = sync
        .find("preview_content_matches(active_key.borrow().as_ref(), &preview.key)")
        .expect("asset preview sync must retain its content cache guard");
    assert!(
        highlight_pos < cache_hit_pos,
        "selection highlight must update before an unchanged content key skips reload"
    );
}

#[test]
fn asset_structure_ui_templates_live_on_native_context_menu() {
    let hierarchy_src = include_str!("../../ui/panels/hierarchy.slint");
    let inspector_src = include_str!("../../ui/panels/inspector.slint");
    let panel_start = hierarchy_src
        .find("export component AssetStructurePanel inherits Rectangle")
        .expect("AssetStructurePanel must exist");
    let panel = &hierarchy_src[panel_start..];

    assert!(
        !panel.contains("compact-template-buttons")
            && !panel.contains("tooltip: \"Add Panel\";")
            && !panel.contains("tooltip: \"Add Label\";")
            && !panel.contains("tooltip: \"Add Button\";")
            && !panel.contains("icon: Icons.plus;"),
        "UI template insertion must not live in visible toolbar buttons"
    );
    assert!(
            !inspector_src.contains("UiTemplateRow")
                && !inspector_src.contains("ui-template-row")
                && !inspector_src.contains("EditorBridge.insert-ui-template("),
            "Inspector must not expose visible UI template buttons; creation belongs on the Asset Structure context menu"
        );
    assert_eq!(
        panel
            .matches("ui-template-ctx := ContextMenuArea {")
            .count(),
        1,
        "Asset Structure must expose one native UI template context menu"
    );

    let menu_start = panel
        .find("ui-template-ctx := ContextMenuArea {")
        .expect("Asset Structure template context menu must exist");
    let menu_end = panel[menu_start..]
        .find("Rectangle {")
        .expect("context menu declaration should end before wrapped content")
        + menu_start;
    let menu = &panel[menu_start..menu_end];
    assert!(
            menu.contains("enabled: false;"),
            "UI template context menu auto-trigger must stay disabled and be shown by right-click handlers"
        );
    assert_eq!(
        menu.matches("enabled: EditorBridge.asset-structure-authorable;")
            .count(),
        8,
        "each UI template item must be gated on an authorable UIDocument asset"
    );
    assert!(
        menu.contains("title: \"Add Element\";"),
        "template inserts must live under the `Add Element` submenu"
    );
    // The full runtime element vocabulary, each inserting under the selected
    // element via `insert-ui-template`.
    for (title, call) in [
        ("Panel", "\"panel\");"),
        ("Label", "\"label\");"),
        ("Button", "\"button\");"),
        ("Image", "\"image\");"),
        ("Input", "\"input\");"),
        ("Toggle", "\"toggle\");"),
        ("Slider", "\"slider\");"),
        ("Video", "\"video\");"),
    ] {
        assert!(
            menu.contains(&format!("title: \"{title}\";")),
            "the context menu must expose `{title}`"
        );
        assert!(menu.contains(call), "{title} must call `{call}`");
    }
    // Element operations act on the right-clicked (now selected) element and
    // dispatch through the service via their own bridge callbacks.
    for (title, call) in [
        ("Rename", "EditorBridge.renaming-ui-element-id ="),
        ("Duplicate", "EditorBridge.duplicate-ui-element("),
        ("Delete", "EditorBridge.delete-ui-element("),
    ] {
        assert!(
            menu.contains(&format!("title: \"{title}\";")),
            "the context menu must expose `{title}`"
        );
        assert!(menu.contains(call), "{title} must dispatch `{call}`");
    }

    let row_right_click_pos = panel
        .find("EditorBridge.select-asset-structure-row(row.id);")
        .expect("row right-click must select the target element");
    let row_branch = &panel[row_right_click_pos..];
    let row_show_pos = row_branch
        .find("ui-template-ctx.show(")
        .expect("row right-click must show the UI template menu");
    assert!(
        row_branch[..row_show_pos].contains("EditorBridge.select-asset-structure-row(row.id);"),
        "row right-click must select the element before showing template actions"
    );
    assert!(
        row_branch[..row_show_pos].contains("Tooltips.tooltip-text = \"\";"),
        "row right-click must clear the overlay tooltip before showing the menu"
    );
    assert!(
            panel.contains("bg-context-touch := TouchArea {")
                && panel.matches("EditorBridge.asset-structure-authorable").count() >= 5
                && panel.contains("ui-template-ctx.show({"),
            "empty-space and row right-clicks must expose the same template menu only for authorable documents"
        );

    let bg_start = panel
        .find("bg-context-touch := TouchArea {")
        .expect("empty-space context target must exist");
    let bg_end = panel[bg_start..]
        .find("VerticalLayout {")
        .expect("empty-space context target should end before panel content")
        + bg_start;
    let bg_context = &panel[bg_start..bg_end];
    let clear_pos = bg_context
        .find("EditorBridge.select-asset-structure-row(\"\");")
        .expect("empty-space right-click must clear the selected element target");
    let show_pos = bg_context
        .find("ui-template-ctx.show(")
        .expect("empty-space right-click must show the UI template menu");
    assert!(
        clear_pos < show_pos,
        "empty-space right-click must target <body> before the native menu blocks"
    );
}

/// INVARIANT: hierarchy row actions live on a NATIVE right-click context menu,
/// not the old per-row "..." ellipsis button + hand-rolled PopupWindow. The
/// ellipsis `NodeActionsButton` and the `node-menu` PopupWindow (with its
/// detached anchor rectangle) are gone; a single panel-level `ContextMenuArea`
/// hosts a `Menu` with the same actions, shown programmatically from the row's
/// right-button branch. This guards the tombstone (no button / no popup) and the
/// new shape: the Menu carries every action title, the gated items keep their
/// enabled expressions, and the row right-click selects the node BEFORE `show()`
/// (the items act on the selection, and the native menu blocks synchronously, so
/// the select must run first). The hierarchy header create button is also gone:
/// root creation is owned by the Node menu so it cannot drift from the toolbar.
#[test]
fn hierarchy_row_actions_use_native_context_menu() {
    let hierarchy_src = include_str!("../../ui/panels/hierarchy.slint");

    // Tombstone: the ellipsis button component and the node-menu PopupWindow
    // (plus its anchor) are gone.
    assert!(
        !hierarchy_src.contains("NodeActionsButton"),
        "the per-row ellipsis NodeActionsButton must be removed from hierarchy.slint"
    );
    assert!(
        !hierarchy_src.contains("node-menu"),
        "the hand-rolled node-menu PopupWindow (and its anchor) must be removed"
    );
    assert!(
        !hierarchy_src.contains("HierarchyCreateButton")
            && !hierarchy_src.contains("CreatePresetRow"),
        "the hierarchy header add icon and its create popup must be removed"
    );

    // Presence: exactly one panel-level ContextMenuArea hosting a Menu. Its
    // auto-trigger is dead (the row TouchAreas swallow right-down), so it must be
    // shown programmatically — `enabled: false` makes that explicit.
    assert_eq!(
        hierarchy_src
            .matches("node-ctx := ContextMenuArea {")
            .count(),
        1,
        "the hierarchy panel must wrap its content in one ContextMenuArea (node-ctx)"
    );
    assert!(
        hierarchy_src.contains("enabled: false;"),
        "the ContextMenuArea auto-trigger must be disabled; the row shows it via show()"
    );

    // The Menu carries every action title, in popup order, as plain text items
    // (no `icon:` — native macOS menus are text-only, matching the MenuBar).
    // "Create Child Node" is a managed-declaration-driven submenu; its title
    // is still present as the submenu title.
    for title in [
        "Create Child Node",
        "Rename",
        "Duplicate",
        "Save as Node Asset",
        "Delete",
    ] {
        assert!(
            hierarchy_src.contains(&format!("title: \"{title}\";")),
            "the context menu must keep the `{title}` action as a MenuItem title"
        );
    }

    // "Mark for Reparent" and "Move Marked Here" carry extra explanatory text
    // (findings E30 and N14): the former documents the drag-and-drop gesture as
    // an equivalent one-step alternative; the latter folds the marked node's
    // name (or the lack of one) straight into the title, since native MenuItem
    // has no separate caption/tooltip slot to hang the enable-state
    // explanation off of. Both must still open with the original action name so
    // the item reads as the same action, just clarified.
    assert!(
        hierarchy_src.contains("title: \"Mark for Reparent (or drag a row to move it directly)\";"),
        "the context menu must keep `Mark for Reparent` as a MenuItem title, with a drag hint"
    );
    assert!(
        hierarchy_src
            .contains("\"Move Marked Here (\" + EditorBridge.reparent-mark-status + \")\"")
            && hierarchy_src.contains("\"Move Marked Here (nothing marked)\""),
        "the context menu must keep `Move Marked Here` as a MenuItem title, naming the marked node"
    );

    // The Create Child Node submenu iterates managed declarations and gates
    // them to the dimensions a child may legally hang off the selected parent:
    // general always, dimensional entries only under a same-dimension parent.
    // The right-click resolves the selection for the clicked row first (via
    // `select-node-for-context`, which makes the clicked row the active target),
    // so `create-target-dimension` reflects the clicked parent.
    assert!(
        hierarchy_src.contains("for entry in EditorBridge.node-create-menu-entries: MenuItem"),
        "the Create Child Node submenu must be driven by managed node declarations"
    );
    assert!(
            hierarchy_src.contains(
                "enabled: entry.dimension == \"general\" || EditorBridge.create-target-dimension == entry.dimension;"
            ),
            "managed Create Child entries must be gated by declaration dimension"
        );

    // The gated items keep their enabled expressions. Rename's
    // gate spans two lines; match the load-bearing operands rather than the
    // exact wrap so a reflow does not break the guard.
    assert!(
        hierarchy_src.contains("enabled: EditorBridge.inspector-can-rename")
            && hierarchy_src.contains("&& EditorBridge.inspector-selection-count == 1;"),
        "Rename must stay gated on inspector-can-rename && one-node selection"
    );
    assert!(
        hierarchy_src.contains("enabled: EditorBridge.inspector-selection-count == 1;"),
        "Save as Node Asset must stay gated on a single-node selection"
    );
    assert!(
        hierarchy_src.contains("enabled: EditorBridge.reparent-mark-status != \"\";"),
        "Move Marked Here must stay gated on a pending reparent mark"
    );

    // Each item fires the matching EditorBridge callback. The Create Child Node
    // submenu passes the managed declaration id through the same callback the
    // Node menu uses; from the hierarchy context menu they parent under the
    // selection when legal.
    for call in [
        "EditorBridge.create-node-preset(entry.id);",
        "EditorBridge.renaming-node-id = EditorBridge.selected-node-id;",
        "EditorBridge.duplicate-node();",
        "EditorBridge.save-node-asset();",
        "EditorBridge.mark-reparent-source();",
        "EditorBridge.move-into-selected();",
        "EditorBridge.delete-node();",
    ] {
        assert!(
            hierarchy_src.contains(call),
            "the context menu must keep firing `{call}`"
        );
    }

    // The row's right-button branch resolves the selection BEFORE showing the
    // menu (Unity-parity: preserve the set when the row is already selected, else
    // replace it with this row), and `show()` is the last act.
    let down_pos = hierarchy_src
        .find("event.button == PointerEventButton.right")
        .expect("the row TouchArea must add a right-button branch");
    let branch = &hierarchy_src[down_pos..];
    let select_pos = branch
        .find("EditorBridge.select-node-for-context(row.id);")
        .expect("the right-click branch must resolve the row's selection for the context menu");
    let show_pos = branch
        .find("node-ctx.show(")
        .expect("the right-click branch must show the context menu");
    assert!(
        select_pos < show_pos,
        "the right-click branch must resolve the selection BEFORE node-ctx.show() so the \
             synchronously-blocking native menu's items act on the settled selection"
    );
    // The overlay tooltip is cleared so it does not linger over the native menu.
    assert!(
        branch[..show_pos].contains("Tooltips.tooltip-text = \"\";"),
        "the right-click branch must clear the overlay tooltip before show()"
    );
}

/// `reference-picker-opened` makes the picker-open kind/asset-kind main-owned
/// (so a floating picker is not clobbered by the view-state mirror). Like every
/// panel action it must be forwarded floating-to-main, or opening a reference
/// picker in a floated Inspector window would write the floating bridge and
/// never reach the main-owned state the sink reads.
#[test]
fn reference_picker_opened_is_forwarded() {
    let forwarder_src = include_str!("floating_forwarders.rs");
    let forwarders = forwarder_block(forwarder_src);
    assert!(
        forwarders.contains("on_reference_picker_opened"),
        "reference-picker-opened must be forwarded in \
             wire_floating_action_forwarders so a floating picker reaches main-owned state"
    );
}

/// The floating window must own a root FocusScope with the same recovery as
/// MainWindow: `give-root-focus` (the focus-window-root target) plus a
/// `changed has-focus` that clears `text-input-focused`. Without it a popup
/// search field opened in a floating window could not restore focus to that
/// window's own root on close.
#[test]
fn floating_window_has_root_focus_recovery() {
    let region_src = include_str!("../../ui/dock/region.slint");
    assert!(
        region_src.contains("public function give-root-focus()"),
        "FloatingPanelWindow must expose give-root-focus for focus-window-root"
    );
    assert!(
        region_src.contains("root-scope := FocusScope"),
        "FloatingPanelWindow must wrap its content in a root FocusScope"
    );
    assert!(
        region_src.contains("EditorBridge.set-text-focus(false)"),
        "FloatingPanelWindow's root scope must clear text-input-focused when it \
             regains focus (e.g. after a popup search field closes)"
    );
}

/// INVARIANT: every panel's (and the dock tab strip's) LEADING content inset —
/// the gap from the left border to the first glyph/icon — is the single shared
/// `Theme.content-inset`, so the first column lines up at the same distance
/// across every surface. The user complained that panels sat at inconsistent
/// distances (4 / 6 / 10 px) from their borders; normalizing the leading inset
/// to one constant is the fix. This guards against a new panel (or an edit to
/// an existing one) reintroducing a bespoke leading inset.
///
/// Tree-row leading insets add `depth * indent-step` and the inspector's deeper
/// columns add a fixed delta, both ON TOP of `content-inset`, so those sites are
/// asserted to reference `content-inset` rather than to equal a literal.
/// Deliberately NOT asserted (internal gutters, not border-to-content): the
/// profiler detail-column 4px gutters, the grid-tile 6px card padding, field /
/// reference-control inner padding, and the floating overlay insets.
#[test]
fn all_panel_insets_use_content_inset() {
    // The shared constant exists and is the 8px the tab strip already used.
    let theme_src = include_str!("../../ui/theme.slint");
    assert!(
        theme_src.contains("out property <length> content-inset: 8px;"),
        "Theme.content-inset must be defined as the shared 8px leading inset"
    );

    let region_src = include_str!("../../ui/dock/region.slint");
    let hierarchy_src = include_str!("../../ui/panels/hierarchy.slint");
    let assets_src = include_str!("../../ui/panels/assets.slint");
    let log_src = include_str!("../../ui/panels/log.slint");
    let debugger_src = include_str!("../../ui/panels/debugger.slint");
    let tasks_src = include_str!("../../ui/panels/tasks.slint");
    let profiler_src = include_str!("../../ui/panels/profiler.slint");
    let game_view_src = include_str!("../../ui/panels/game_view.slint");
    let viewport_src = include_str!("../../ui/panels/viewport.slint");
    let inspector_src = include_str!("../../ui/panels/inspector.slint");

    // Every normalized leading-inset site references the shared constant. The
    // count is the minimum a faithful normalization keeps; an edit may add more
    // (a new panel reusing the inset) but must never drop below it.
    let sites: &[(&str, &str, usize)] = &[
        // Dock tab strips: docked per-tab leading + floating tab leading.
        ("region.slint", region_src, 2),
        // Hierarchy: reparent-mark strip, filter header, tree rows.
        ("hierarchy.slint", hierarchy_src, 3),
        // Assets: folder-tree rows, breadcrumb header, selection strip,
        // dense-list folder rows, dense-list asset rows.
        ("assets.slint", assets_src, 5),
        // Log: action strip, log rows, selected-detail pane.
        ("log.slint", log_src, 3),
        // Debugger: status strip + diagnostic rows.
        ("debugger.slint", debugger_src, 2),
        // Tasks: job rows + footer strip.
        ("tasks.slint", tasks_src, 2),
        // Profiler: controls strip (the detail-column 4px gutters stay).
        ("profiler.slint", profiler_src, 1),
        // Game View: header strip.
        ("game_view.slint", game_view_src, 1),
        // Viewport: bottom status strip.
        ("viewport.slint", viewport_src, 1),
        // Inspector: node footer + asset footer (the absolute-x leading columns
        // are asserted separately below).
        ("inspector.slint", inspector_src, 3),
    ];
    for (name, src, min) in sites {
        let n = src.matches("Theme.content-inset").count();
        assert!(
            n >= *min,
            "{name}: expected at least {min} leading insets to reference \
                 Theme.content-inset, found {n}"
        );
    }

    // The inspector's absolute-x leading columns (header checkbox/chevron,
    // section-header chevron, field-row leading) are anchored to the constant
    // so every indent level shifts together; deeper columns add their delta.
    for needle in [
        "property <length> checkbox-x: Theme.content-inset;",
        "property <length> chevron-x: Theme.content-inset;",
        "property <length> leading-padding: Theme.content-inset + 6px;",
    ] {
        assert!(
            inspector_src.contains(needle),
            "inspector.slint must anchor its leading column to the constant: `{needle}`"
        );
    }

    // No normalized header/row leading inset still uses the legacy per-strip
    // (`panel-pad-h`) or per-row (`row-pad-h`) horizontal pads: those left a
    // 6px gap while the tab strip used 8px, which is exactly the inconsistency
    // being removed. The constants stay defined (other chrome may still use
    // them), but no leading inset references them anymore.
    for (name, src) in [
        ("hierarchy.slint", hierarchy_src),
        ("assets.slint", assets_src),
        ("log.slint", log_src),
        ("debugger.slint", debugger_src),
        ("tasks.slint", tasks_src),
        ("profiler.slint", profiler_src),
        ("game_view.slint", game_view_src),
    ] {
        assert!(
            !src.contains("padding-left: Theme.panel-pad-h")
                && !src.contains("padding-left: Theme.row-pad-h"),
            "{name}: a leading inset still uses panel-pad-h / row-pad-h; \
                 normalize it to Theme.content-inset"
        );
    }
}

#[test]
fn game_view_input_surface_covers_rendered_frame() {
    let game_view_src = include_str!("../../ui/panels/game_view.slint");
    let touch = game_view_src
        .find("TouchArea {")
        .expect("Game View must declare a pointer input TouchArea");
    let tail = &game_view_src[touch..];

    assert!(
            tail.contains("width: 100%;") && tail.contains("height: 100%;"),
            "Game View pointer input must cover the rendered frame so runtime UI hit-testing uses the same area the player sees"
        );
}

/// INVARIANT: the top-strip transport cluster sits FLAT on the toolbar — the
/// three Play/Pause/Step segments are parented directly on the strip with no
/// wrapping bordered/rounded `header-bg` box. The user reported the buttons
/// reading as a boxed-off widget ("the top right play pause button should be
/// directly on the top panel"); the fix drops the enclosing Rectangle and
/// lays the `cluster` HorizontalLayout straight onto the strip, each
/// ToolButton drawing its own hover/active chrome. The cluster's
/// trailing edge is anchored to `Theme.content-inset` so it respects the same
/// edge distance as every other panel.
///
/// The match is scoped to the strip block — from the toolbar-strip-height
/// Rectangle that opens the strip up to the `cluster :=` layout — so an
/// unrelated `header-bg` elsewhere in the (large) file can't mask a
/// regression here.
#[test]
fn transport_cluster_has_no_enclosing_box() {
    let main_src = include_str!("../../ui/main.slint");

    // Locate the toolbar strip and the transport cluster within it.
    let strip_marker = "height: Theme.toolbar-strip-height;";
    let strip_start = main_src
        .find(strip_marker)
        .expect("toolbar strip (Theme.toolbar-strip-height Rectangle) must exist");
    let cluster_marker = "cluster := HorizontalLayout {";
    let cluster_start = main_src
        .find(cluster_marker)
        .expect("transport cluster HorizontalLayout must exist");
    assert!(
        cluster_start > strip_start,
        "the transport cluster must live inside the toolbar strip"
    );

    // The strip-to-cluster region holds only the strip background, the bottom
    // hairline, and the cluster's leading comment — no wrapping box. A
    // `header-bg` background here would be the old enclosing Rectangle.
    let strip_head = &main_src[strip_start..cluster_start];
    assert!(
        !strip_head.contains("Theme.header-bg"),
        "the transport cluster must NOT be wrapped in a header-bg box; \
             parent the cluster directly on the strip"
    );
    // The old box also carried its own rounded border; with the box gone,
    // neither a border nor a radius should appear before the cluster.
    assert!(
        !strip_head.contains("border-radius: 4px"),
        "no rounded enclosing box should precede the transport cluster"
    );

    // The cluster itself is the bare layout (no background / border of its
    // own) and is pinned to the shared trailing inset.
    let cluster_block = &main_src[cluster_start..];
    let cluster_body_end = cluster_block
        .find("ToolButton {")
        .expect("cluster must contain a ToolButton");
    let cluster_header = &cluster_block[..cluster_body_end];
    assert!(
        cluster_header.contains("parent.width - self.width - Theme.content-inset"),
        "the transport cluster's trailing edge must honour Theme.content-inset"
    );
    for forbidden in ["background:", "border-width", "border-radius"] {
        assert!(
            !cluster_header.contains(forbidden),
            "the transport cluster layout must not declare `{forbidden}`: \
                 it sits flat on the strip with no enclosing box"
        );
    }
}

/// INVARIANT: transport menu items and buttons must read the explicit
/// capabilities produced from `PlaySessionState`, not re-derive actions from
/// broad `is-playing` / `is-paused` booleans. Transitional states such as
/// Starting, Stepping, and Stopping must show the exact backend commands that
/// can run.
#[test]
fn transport_chrome_uses_play_capability_properties() {
    for (name, src) in [
        ("main.slint", include_str!("../../ui/main.slint")),
        ("region.slint", include_str!("../../ui/dock/region.slint")),
    ] {
        for required in [
            "EditorBridge.can-stop-play",
            "EditorBridge.can-enter-play",
            "EditorBridge.can-pause-play",
            "EditorBridge.can-step-frame",
        ] {
            assert!(
                src.contains(required),
                "{name}: transport chrome must bind to `{required}`"
            );
        }
        for forbidden in [
            "enabled: EditorBridge.is-playing || !EditorBridge.is-building",
            "enabled: EditorBridge.is-playing;",
            "enabled: EditorBridge.is-playing && EditorBridge.is-paused",
        ] {
            assert!(
                !src.contains(forbidden),
                "{name}: transport chrome must not use the old coarse gate `{forbidden}`"
            );
        }
    }
    assert!(
        include_str!("../../ui/main.slint")
            .contains("EditorBridge.is-playing ? EditorBridge.play-state-label : \"\""),
        "main.slint status bar must show the exact play-state label while play mode is active"
    );
}

/// INVARIANT: the Debugger header reports the exact play state label exported
/// by Rust. It must not collapse Starting/Stepping/Stopping/Failed into a
/// generic running/paused text derived from two booleans.
#[test]
fn debugger_header_uses_exact_play_state_label() {
    let debugger_src = include_str!("../../ui/panels/debugger.slint");
    let region_src = include_str!("../../ui/dock/region.slint");
    assert!(
        debugger_src.contains("play-state-label"),
        "DebuggerPanel must expose the exact play-state label"
    );
    assert!(
        debugger_src.contains("\"Play session: \" + root.play-state-label"),
        "DebuggerPanel header must render the exact play-state label"
    );
    assert!(
        !debugger_src.contains("Play session running")
            && !debugger_src.contains("Play session paused"),
        "DebuggerPanel must not synthesize generic running/paused labels"
    );
    assert!(
        region_src.contains("play-state-label: EditorBridge.play-state-label;"),
        "PanelBody must feed the bridge's exact play-state label into DebuggerPanel"
    );
}

/// INVARIANT: a DockLeaf draws NO outline of its own. The user reported
/// "multiple parallel gray lines" between adjacent panels: each leaf used to
/// stamp a 1px border on all four sides, so two leaves flanking a gutter showed
/// two leaf borders PLUS the splitter's 2px rest stripe — up to four lines in
/// the 4px gap. The fix drops the leaf's border-width/color/radius entirely;
/// the single hairline between panels is now only the splitter rest stripe
/// (guarded by `splitter_rest_stripe_is_single_line`). This asserts the leaf
/// root declares no resting border so a future edit can't reintroduce the
/// doubled lines.
///
/// The match is scoped to the DockLeaf root block (its `background:
/// Theme.panel-bg;` line up to the first child `Rectangle {`) so unrelated,
/// legitimate borders elsewhere in the file — the dock-out icon's hover button
/// radius and the transient drop-highlight overlays — don't trip the guard.
#[test]
fn dock_leaf_has_no_self_border() {
    let region_src = include_str!("../../ui/dock/region.slint");
    let leaf_marker = "export component DockLeaf inherits Rectangle {";
    let start = region_src
        .find(leaf_marker)
        .expect("DockLeaf component must exist");
    // The leaf root's own properties run from the component header to its first
    // child element (the tab-strip `Rectangle {`). Borders are only declared in
    // that header region; everything after is child chrome.
    let after_header = &region_src[start + leaf_marker.len()..];
    let body_start = after_header
        .find("Rectangle {")
        .expect("DockLeaf must contain a child Rectangle (the tab strip)");
    let root_block = &after_header[..body_start];
    assert!(
        root_block.contains("background: Theme.panel-bg;"),
        "sanity: the captured DockLeaf root block should hold its background"
    );
    for forbidden in ["border-width", "border-color", "border-radius"] {
        assert!(
            !root_block.contains(forbidden),
            "DockLeaf root must not declare `{forbidden}`: leaves draw no self-\
                 outline, or adjacent panels stack doubled gray lines along the gutter"
        );
    }
}

/// INVARIANT: the splitter's RESTING separator is exactly one 1px hairline in
/// `Theme.border` — the sole line shown between two adjacent panels. The active
/// (hover/drag) affordance still swells to 4px accent with grip dots; that is
/// deliberately unchanged. This guards the rest dimensions against drifting back
/// to the old 2px stripe (which, stacked against the former leaf borders, read as
/// a thick smudge of gray lines) and against the rest color losing `Theme.border`.
#[test]
fn splitter_rest_stripe_is_single_line() {
    let region_src = include_str!("../../ui/dock/region.slint");
    // The rest/active stripe is the SplitHandle child whose size ternaries pick
    // 1px at rest and 4px when active, colored border-at-rest / accent-when-active.
    assert!(
        region_src.contains("width: sp.vertical ? (root.active ? 4px : 1px) : parent.width;"),
        "splitter rest stripe width must be 1px (active 4px) on the vertical axis"
    );
    assert!(
        region_src.contains("height: sp.vertical ? parent.height : (root.active ? 4px : 1px);"),
        "splitter rest stripe height must be 1px (active 4px) on the horizontal axis"
    );
    assert!(
        region_src.contains("background: root.active ? Theme.accent : Theme.border;"),
        "splitter rest stripe must paint Theme.border at rest (Theme.accent when active)"
    );
    // Belt-and-suspenders: the old 2px rest size must be gone from the stripe.
    assert!(
        !region_src.contains("(root.active ? 4px : 2px)"),
        "the old 2px splitter rest stripe must be replaced by the 1px hairline"
    );
}

/// INVARIANT: panel re-docking is drag-based, not button-based. The user asked
/// for "drag focus instead of button based"; the per-tab dock-out icon (and its
/// `dock-out-panel` callback) were removed in favor of a hand-rolled tab drag.
/// This asserts the button and its callback are gone from the UI and the Rust
/// wiring so a regression can't quietly reintroduce the old affordance. The
/// `dock-floating-panel` fallback (the floating-window header's dock-back button
/// and the Window menu) deliberately stays.
#[test]
fn dock_out_button_and_callback_are_removed() {
    let region_src = include_str!("../../ui/dock/region.slint");
    let bridge_src = include_str!("../../ui/bridge.slint");
    let main_src = include_str!("../main.rs");

    assert!(
        !region_src.contains("dock-out-panel"),
        "the per-tab dock-out button (dock-out-panel) must be removed from region.slint"
    );
    assert!(
        !region_src.contains("Dock out "),
        "the dock-out tooltip must be gone with the button"
    );
    assert!(
        !bridge_src.contains("callback dock-out-panel"),
        "the dock-out-panel callback must be removed from the bridge"
    );
    // Match the call-site patterns. The needles are assembled at runtime from
    // fragments so this assertion's own source (scanned via include_str! of
    // main.rs) does not contain the contiguous string it searches for.
    let handler_needle = format!("bridge.on_{}", "dock_out_panel");
    let forwarder_needle = format!("forward1!(on_{}", "dock_out_panel");
    assert!(
        !main_src.contains(&handler_needle),
        "the dock-out-panel handler registration must be removed from main.rs"
    );
    assert!(
        !main_src.contains(&forwarder_needle),
        "the dock-out-panel floating forwarder must be removed from main.rs"
    );
    // The floating-window dock-back fallback survives.
    assert!(
        region_src.contains("EditorBridge.dock-floating-panel(root.panel-id)"),
        "the floating-window header must keep its dock-floating-panel button"
    );
}

/// INVARIANT: the per-tab drag is a hand-rolled TouchArea, and the panel-tab
/// drag mime ("application/x-acacia-panel") is gone from the ENTIRE codebase.
/// Slint's DragArea has no move stream / avatar / pre-release hover feedback, so
/// the Unity-style drag-dock is streamed through a TouchArea's synchronous
/// `moved`/`pointer-event` (mirroring the hierarchy reparent drag). The asset
/// drag marker ("application/x-acacia-asset", used by hierarchy/inspector/assets
/// through the shell-side payload helpers since Slint 1.17) must stay untouched.
#[test]
fn panel_tab_drag_is_touch_area_with_no_mime() {
    let region_src = include_str!("../../ui/dock/region.slint");
    let bridge_src = include_str!("../../ui/bridge.slint");

    // The tab strip's per-tab loop is a Rectangle hosting a TouchArea (not a
    // DragArea), firing the hand-rolled drag callbacks.
    assert!(
        region_src.contains("for tab[ti] in leaf.tabs: Rectangle {"),
        "the per-tab control must be a plain Rectangle (drag handled by an inner TouchArea)"
    );
    assert!(
        region_src.contains("EditorBridge.panel-drag-started(tab.panel-id)")
            && region_src.contains("EditorBridge.panel-drag-moved(")
            && region_src.contains("EditorBridge.panel-drag-dropped("),
        "the tab TouchArea must fire panel-drag-started/moved/dropped"
    );
    // The tab still selects below the drag threshold.
    assert!(
        region_src.contains("EditorBridge.select-tab(root.leaf-index, ti)"),
        "a sub-threshold tab release must still select the tab"
    );
    let tab_loop_start = region_src
        .find("for tab[ti] in leaf.tabs: Rectangle {")
        .expect("the per-tab loop must exist");
    let tab_loop_block = &region_src[tab_loop_start..];
    let label_pos = tab_loop_block
        .find("label := Text")
        .expect("the tab label must exist");
    let touch_pos = tab_loop_block
        .find("tab-touch := TouchArea {")
        .expect("the tab hit target must exist");
    assert!(
        touch_pos > label_pos,
        "the tab TouchArea must be declared after the label so it stays topmost"
    );
    let tab_touch_start = region_src
        .find("tab-touch := TouchArea {")
        .expect("the per-tab TouchArea must exist");
    let tab_touch_block = &region_src[tab_touch_start..];
    let tab_touch_end = tab_touch_block
        .find("TooltipBubble")
        .expect("the tab tooltip follows the hit target");
    let tab_touch_block = &tab_touch_block[..tab_touch_end];
    for needle in ["x: 0;", "y: 0;", "width: 100%;", "height: 100%;"] {
        assert!(
            tab_touch_block.contains(needle),
            "the tab TouchArea must fill the visible tab hit target: `{needle}`"
        );
    }

    // The panel mime is gone from every UI source; the asset mime stays.
    for (name, src) in [
        ("region.slint", region_src),
        ("bridge.slint", bridge_src),
        ("assets.slint", include_str!("../../ui/panels/assets.slint")),
        (
            "hierarchy.slint",
            include_str!("../../ui/panels/hierarchy.slint"),
        ),
        (
            "inspector.slint",
            include_str!("../../ui/panels/inspector.slint"),
        ),
        ("main.slint", include_str!("../../ui/main.slint")),
    ] {
        assert!(
            !src.contains("application/x-acacia-panel"),
            "{name} must not reference the removed panel-drag mime"
        );
    }
    // The asset-drag marker is untouched. Since Slint 1.17 made drag payloads
    // opaque `data-transfer` values, the marker lives host-side (the payload
    // helpers in asset_actions/world.rs) and the hierarchy drop target gates
    // on it through the bridge's `asset-drag-id` check.
    assert!(
        include_str!("asset_actions/world.rs").contains("application/x-acacia-asset"),
        "the asset-drag marker must remain in the shell-side payload helpers"
    );
    assert!(
        include_str!("../../ui/panels/hierarchy.slint").contains("EditorBridge.asset-drag-id"),
        "the hierarchy drop target must gate on the shell-side asset-drag check"
    );
}

/// INVARIANT: the panel-tab drag globals that a floating tab reads (the active
/// flag and the dragged panel id) are mirrored to every floating bridge by
/// `copy_bridge_view_state`. The drag handlers run on MAIN (floating tabs
/// forward their coordinates there); without the mirror, a floating tab's
/// release/`moved` comparison against `panel-drag-panel-id` would never match,
/// so dragging a tab in a floating window would be inert.
#[test]
fn panel_drag_state_is_synced_to_floating_windows() {
    let surface_sync_src = include_str!("surface_sync.rs");
    let start = surface_sync_src
        .find("fn copy_bridge_view_state")
        .expect("copy_bridge_view_state must exist");
    let body = &surface_sync_src[start..];
    // Every other function in this file is `pub(super) fn` (not bare `fn`), so
    // that is the real next-declaration marker; a plain `\nfn ` search never
    // matches and silently falls through to end-of-file, letting later
    // functions' unrelated setters leak into this scan.
    let end = body
        .find("\npub(super) fn ")
        .map(|n| start + n)
        .unwrap_or(surface_sync_src.len());
    let body = &surface_sync_src[start..end];
    for setter in [
        "set_panel_drag_active(source.get_panel_drag_active())",
        "set_panel_drag_panel_id(source.get_panel_drag_panel_id())",
        "set_panel_drag_title(source.get_panel_drag_title())",
    ] {
        assert!(
            body.contains(setter),
            "copy_bridge_view_state must mirror the panel-drag state: `{setter}`"
        );
    }
}

/// INVARIANT: the panel-tab drag callbacks are forwarded floating-to-main, like
/// every other panel action. The single DockState + drag overlay live on the
/// MAIN window; a tab dragged in a floating window must reach them or the drag
/// is a silent no-op. The dock-area origin (which translates the floating
/// window's window-relative drag coordinates) is forwarded too.
#[test]
fn panel_drag_callbacks_are_forwarded() {
    let forwarder_src = include_str!("floating_forwarders.rs");
    let forwarders = forwarder_block(forwarder_src);
    for on_ident in [
        "on_panel_drag_started",
        "on_panel_drag_moved",
        "on_panel_drag_dropped",
        "on_panel_drag_cancelled",
        "on_dock_area_origin",
    ] {
        assert!(
            forwarders.contains(on_ident),
            "wire_floating_action_forwarders must forward `{on_ident}` \
                 so a floating-window tab drag reaches main"
        );
    }
}

/// INVARIANT: the drag overlay (avatar + drop-zone preview) is gated on
/// `panel-drag-active` and declared near-LAST in the MainWindow root, so
/// Slint's declaration-order z-stacking floats it above every other surface
/// (dock leaves, splitters, the New Project dialog). It draws the squares-2x2
/// heroicon (`Icons.grid`), never a hand-drawn glyph. The ONLY root child
/// permitted after it is the window-root TooltipLayer, which must float above
/// even the drag avatar.
#[test]
fn panel_drag_overlay_is_gated_and_declared_last() {
    let main_src = include_str!("../../ui/main.slint");

    // Root-level overlays are gated by a 4-space-indented `if` (on EditorBridge
    // or, for the tooltip painter, the Tooltips global); deeper-nested `if`s,
    // like the preview's own zone gate, carry more indentation. The drag overlay
    // must be the LAST such root overlay save for the tooltip painter.
    let root_gate = "\n    if EditorBridge.panel-drag-active: Rectangle {";
    let gate_pos = main_src
        .find(root_gate)
        .expect("the drag overlay must be a root-level child gated on panel-drag-active");

    // The New Project dialog (the other root overlay) must precede it.
    let dialog_pos = main_src
        .find("\n    if EditorBridge.new-project-dialog-open: NewProjectDialog {")
        .expect("the New Project dialog overlay must exist");
    assert!(
        dialog_pos < gate_pos,
        "the drag overlay must be declared after the New Project dialog (last in the root)"
    );
    // The only ROOT-level gated children permitted after the drag overlay are
    // the toast overlay (finding X1) and the tooltip painter -- and the
    // tooltip painter must be the LAST of the two, floating above even a
    // toast and the drag avatar.
    let tail = &main_src[gate_pos + root_gate.len()..];
    let after_overlay: Vec<&str> = tail
        .match_indices("\n    if ")
        .map(|(i, _)| tail[i + 1..].lines().next().unwrap_or("").trim())
        .collect();
    assert!(
            after_overlay
                .iter()
                .all(|line| line.contains("TooltipLayer") || line.contains("ToastLayer")),
            "only the ToastLayer and TooltipLayer may be root-level gated children after the drag overlay, found: {after_overlay:?}"
        );
    assert_eq!(
        after_overlay.last().map(|line| line.contains("TooltipLayer")),
        Some(true),
        "the TooltipLayer must be the LAST root-level gated child so tooltips float above even a toast, found: {after_overlay:?}"
    );
    assert!(
        tail.contains("TooltipLayer {"),
        "the TooltipLayer must be declared after the drag overlay so tooltips float on top"
    );
    // Scope the avatar/heroicon checks to the overlay body.
    let tail = &main_src[gate_pos..];

    // The avatar uses the genuine squares-2x2 heroicon, and the preview decodes
    // the zone encoding (center fill vs edge half-pane).
    assert!(
        tail.contains("source: Icons.grid;"),
        "the folded-square avatar must use the Icons.grid (squares-2x2) heroicon"
    );
    assert!(
        tail.contains("EditorBridge.panel-drag-title"),
        "the avatar must show the dragged panel's title"
    );
    assert!(
        tail.contains("EditorBridge.panel-drag-hovered-zone >= 0"),
        "the drop-zone preview must be gated on a resolved hovered zone"
    );
}

/// INVARIANT: the dock-area origin is reported from a FRESH
/// `absolute-position` read at the instant a tab drag arms (region.slint),
/// never from an init-time or `changed absolute-position` push in
/// main.slint. `absolute-position` is not reactive to layout moves, so a
/// one-shot report goes stale (pre-layout zero) and shifts every drag
/// hit-test and zone preview by the height of the chrome above the dock —
/// live symptom: a toolbar-strip drop split the top leaf instead of
/// floating, and previews drew 30px above the leaves.
#[test]
fn dock_area_origin_is_reported_at_drag_arm() {
    let region_src = include_str!("../../ui/dock/region.slint");
    let arm = region_src
        .find("EditorBridge.panel-drag-started(")
        .expect("the tab drag-arm site must exist in region.slint");
    let report = region_src[..arm]
        .rfind("EditorBridge.dock-area-origin(")
        .expect("the drag-arm site must report a fresh dock-area origin first");
    assert!(
        region_src[report..arm].contains("root.absolute-position.x - root.leaf.x")
            && region_src[report..arm].contains("root.absolute-position.y - root.leaf.y"),
        "the origin must be the leaf's fresh window position minus its solved area rect"
    );

    let main_src = include_str!("../../ui/main.slint");
    assert!(
        !main_src.contains("EditorBridge.dock-area-origin("),
        "main.slint must not push the dock-area origin (such reports go stale)"
    );
}

/// INVARIANT: a single window-root TooltipLayer paints tooltips above all
/// chrome in every OS window. Inline TooltipBubble rectangles were clipped by
/// `clip: true` ancestors and out-stacked by declaration order, so the painter
/// must live LAST in each window root — after the panel-drag overlay in
/// MainWindow, and inside FloatingPanelWindow.
#[test]
fn tooltip_layer_present_in_both_windows_after_drag_overlay() {
    let main_src = include_str!("../../ui/main.slint");
    let region_src = include_str!("../../ui/dock/region.slint");

    // MainWindow: the TooltipLayer is declared AFTER the panel-drag overlay
    // (gated on panel-drag-active), so its instantiation index is higher.
    let overlay = main_src
        .find("if EditorBridge.panel-drag-active:")
        .expect("the panel-drag overlay must exist in main.slint");
    let layer = main_src
        .find("TooltipLayer {")
        .expect("main.slint must instantiate a TooltipLayer");
    assert!(
        layer > overlay,
        "the TooltipLayer must be declared after the panel-drag overlay so it draws on top"
    );
    assert!(
        main_src.contains("if Tooltips.tooltip-text != \"\": TooltipLayer {"),
        "main.slint must gate the TooltipLayer on non-empty tooltip text"
    );

    // FloatingPanelWindow carries its own verbatim-duplicate TooltipLayer.
    assert!(
        region_src.contains("if Tooltips.tooltip-text != \"\": TooltipLayer {"),
        "region.slint's FloatingPanelWindow must instantiate a gated TooltipLayer"
    );
}

/// INVARIANT: TooltipBubble is now an invisible reporter — no fill/border, just
/// a `changed shown` handler that publishes its text + absolute position to the
/// Tooltips globals. The painting moved to TooltipLayer.
#[test]
fn tooltip_bubble_is_invisible_reporter() {
    let tooltip_src = include_str!("../../ui/tooltip.slint");
    let start = tooltip_src
        .find("export component TooltipBubble")
        .expect("TooltipBubble must exist in tooltip.slint");
    let rest = &tooltip_src[start..];
    let end = rest
        .find("\nexport component")
        .map(|n| start + n)
        .expect("TooltipBubble must be followed by another export");
    let bubble = &tooltip_src[start..end];

    assert!(
        !bubble.contains("background:"),
        "the TooltipBubble reporter must not paint a fill (it reports, the layer paints)"
    );
    assert!(
        !bubble.contains("border-width:"),
        "the TooltipBubble reporter must not paint a border"
    );
    assert!(
        bubble.contains("changed shown =>"),
        "the TooltipBubble reporter must publish through a `changed shown` handler"
    );
    assert!(
        bubble.contains("changed text =>"),
        "the TooltipBubble reporter must republish when dynamic tooltip text changes while hovered"
    );
    assert!(
        bubble.contains("Tooltips.tooltip-text = root.text")
            && bubble.contains("self.absolute-position.x")
            && bubble.contains("Tooltips.tooltip-claim == root.my-claim"),
        "the reporter must publish text + absolute position and guard the hide by claim"
    );

    // The painter (TooltipLayer) keeps the bubble fill the inline bubble had.
    assert!(
        tooltip_src.contains("export component TooltipLayer"),
        "tooltip.slint must export the TooltipLayer painter"
    );
    let layer_start = tooltip_src
        .find("export component TooltipLayer")
        .expect("TooltipLayer must exist");
    assert!(
        tooltip_src[layer_start..].contains("background: #050505ee"),
        "the TooltipLayer must paint the dark bubble fill (moved off TooltipBubble)"
    );
}

/// INVARIANT: the tooltip globals are DELIBERATELY NOT mirrored by
/// `copy_bridge_view_state`. Every Slint window owns its own Tooltips global
/// instance and its own TooltipLayer, so each window's reporters drive that
/// window's own bubble — mirroring would cross-publish a hover in one window to
/// every other window's overlay.
#[test]
fn tooltip_globals_not_view_synced() {
    let surface_sync_src = include_str!("surface_sync.rs");
    let start = surface_sync_src
        .find("fn copy_bridge_view_state")
        .expect("copy_bridge_view_state must exist");
    let body = &surface_sync_src[start..];
    // Every other function in this file is `pub(super) fn` (not bare `fn`), so
    // that is the real next-declaration marker; a plain `\nfn ` search never
    // matches and silently falls through to end-of-file. That would let this
    // NEGATIVE assertion wrongly fail on a later, unrelated function's use of
    // the same setter names (e.g. `clear_panel_drag`'s own tooltip-claim
    // clear, finding E19 -- a different, legitimate use of these setters that
    // this test must not see at all).
    let end = body
        .find("\npub(super) fn ")
        .map(|n| start + n)
        .unwrap_or(surface_sync_src.len());
    let body = &surface_sync_src[start..end];
    // Needles assembled at runtime so this test's own source (scanned via
    // include_str! of surface_sync.rs) does not contain the contiguous strings.
    for setter in [
        format!("set_tooltip{}", "_text"),
        format!("set_tooltip{}", "_x"),
        format!("set_tooltip{}", "_y"),
        format!("set_tooltip{}", "_claim"),
    ] {
        assert!(
            !body.contains(&setter),
            "copy_bridge_view_state must NOT mirror per-window tooltip state: `{setter}`"
        );
    }
}

/// INVARIANT: popup-menu rows carry no tooltip. PopupWindow surfaces float ABOVE
/// the window-root TooltipLayer, so a popup row's bubble could never use it, and
/// repo policy bans popup-row tooltips. MenuActionRow lost its TooltipBubble and
/// its `tooltip` property, and no call site passes a `tooltip:` argument.
#[test]
fn menu_action_rows_have_no_tooltips() {
    let widgets_src = include_str!("../../ui/widgets.slint");
    let start = widgets_src
        .find("export component MenuActionRow")
        .expect("MenuActionRow must exist in widgets.slint");
    let rest = &widgets_src[start..];
    let end = rest
        .find("\nexport component")
        .map(|n| start + n)
        .unwrap_or(widgets_src.len());
    let row = &widgets_src[start..end];
    assert!(
        !row.contains("TooltipBubble"),
        "MenuActionRow must not host a TooltipBubble (popups float above the overlay)"
    );
    assert!(
        !row.contains("tooltip"),
        "MenuActionRow must drop its tooltip property entirely"
    );

    // No call site passes a tooltip argument to a MenuActionRow. The tooltip
    // arguments lived only inside `MenuActionRow { … }` blocks; assert none
    // survive in the panels that instantiate menu rows.
    for (name, src) in [
        (
            "hierarchy.slint",
            include_str!("../../ui/panels/hierarchy.slint"),
        ),
        ("assets.slint", include_str!("../../ui/panels/assets.slint")),
        (
            "inspector.slint",
            include_str!("../../ui/panels/inspector.slint"),
        ),
    ] {
        let mut depth = 0i32;
        let mut in_row = false;
        for line in src.lines() {
            if line.contains("MenuActionRow {") && !in_row {
                in_row = true;
                depth = 0;
            }
            if in_row {
                let trimmed = line.trim_start();
                assert!(
                    !trimmed.starts_with("tooltip:"),
                    "{name} must not pass a tooltip argument to a MenuActionRow"
                );
                depth += line.matches('{').count() as i32;
                depth -= line.matches('}').count() as i32;
                if depth <= 0 {
                    in_row = false;
                }
            }
        }
    }
}

/// INVARIANT: FlatSlider never commits mid-gesture. Its intended consumer (the
/// graph's native property rows) rebuilds its for-loop row models on every
/// committed edit, which destroys the delegate items and kills the slider's
/// TouchArea pointer capture. So a scrub streams a LOCAL preview only, and
/// `edited()` fires solely from the pointer-release commit and the inline
/// FlatField's Enter commit -- never from the `moved` scrub handler or the
/// pointer-down arm. This pins the capture-safe commit model at the source level.
#[test]
fn flat_slider_commits_edited_only_on_release_and_inline_commit() {
    let widgets_src = include_str!("../../ui/widgets.slint");
    let start = widgets_src
        .find("export component FlatSlider")
        .expect("FlatSlider must exist in widgets.slint");
    // FlatSlider is the last component in the file, so the region runs to the end.
    let region = &widgets_src[start..];

    // edited() is invoked exactly twice: the pointer-release commit and the inline
    // field's `accepted` (Enter / click-away) commit. Any third occurrence means a
    // mid-gesture commit crept in.
    assert_eq!(
        region.matches("root.edited(").count(),
        2,
        "FlatSlider must call edited() exactly twice: the release commit and the \
         inline-field commit"
    );

    // The `moved` scrub handler streams the local preview and must never commit.
    let moved_start = region
        .find("moved => {")
        .expect("FlatSlider must scrub in a `moved` handler");
    let pointer_start = region[moved_start..]
        .find("pointer-event(event) => {")
        .map(|offset| moved_start + offset)
        .expect("the pointer-event handler must follow the moved handler");
    let moved = &region[moved_start..pointer_start];
    assert!(
        moved.contains("root.preview = root.px-to-value("),
        "the moved handler must stream the local preview"
    );
    assert!(
        !moved.contains("root.edited("),
        "the moved handler must never commit -- preview only"
    );

    // Inside the pointer-event handler, the only commit lives under the release
    // (`up`) branch: the pointer-down arm and the `cancel` abort do not commit.
    let pointer = &region[pointer_start..];
    let up_branch = pointer
        .find("PointerEventKind.up")
        .expect("the pointer-event handler must have a release branch");
    let before_release = &pointer[..up_branch];
    assert!(
        !before_release.contains("root.edited("),
        "neither the pointer-down arm nor the cancel abort may commit"
    );

    // The double-click opens the inline editor rather than committing.
    assert!(
        region.contains("double-clicked => {"),
        "FlatSlider must open its inline editor on double-click"
    );
    assert!(
        region.contains("root.editing = true;"),
        "double-click must swap in the inline FlatField for exact numeric entry"
    );
}

// --- Toast queue (finding X1) ------------------------------------------------

#[test]
fn append_toast_assigns_monotonic_ids_and_records_kind_and_text() {
    let mut entries = Vec::new();
    let mut next_id = 0;

    let first = append_toast(
        &mut entries,
        &mut next_id,
        ToastKind::Info,
        "World saved".into(),
    );
    let second = append_toast(
        &mut entries,
        &mut next_id,
        ToastKind::Error,
        "Save failed: disk full".into(),
    );
    let third = append_toast(
        &mut entries,
        &mut next_id,
        ToastKind::Warn,
        "C# scripts built, but no usable script-field descriptors were found.".into(),
    );

    assert_eq!(first, 0);
    assert_eq!(second, 1);
    assert_eq!(third, 2);
    assert_eq!(next_id, 3);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].id, first);
    assert_eq!(entries[0].text, "World saved");
    assert_eq!(entries[0].kind, ToastKind::Info);
    assert_eq!(entries[1].id, second);
    assert_eq!(entries[1].text, "Save failed: disk full");
    assert_eq!(entries[1].kind, ToastKind::Error);
    assert_eq!(entries[2].id, third);
    assert_eq!(
        entries[2].text,
        "C# scripts built, but no usable script-field descriptors were found."
    );
    assert_eq!(entries[2].kind, ToastKind::Warn);
}

#[test]
fn remove_toast_drops_only_the_matching_id_and_tolerates_a_missing_one() {
    let mut entries = Vec::new();
    let mut next_id = 0;
    let first = append_toast(&mut entries, &mut next_id, ToastKind::Info, "First".into());
    let second = append_toast(&mut entries, &mut next_id, ToastKind::Info, "Second".into());

    // Dismissing a live id removes only that entry, keeping the other intact
    // (a chip's own dismiss click must not clear its siblings).
    remove_toast(&mut entries, first);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, second);

    // Dismissing an id that is no longer present (e.g. the auto-dismiss timer
    // firing just after the user already clicked the chip away) is a no-op,
    // not a panic.
    remove_toast(&mut entries, first);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, second);
}

/// INVARIANT: a successful Build Scripts completion that carries a
/// descriptor-manifest warning must also raise a `ToastKind::Warn` toast, not
/// just a buried console entry -- this is `ToastKind::Warn`'s one real
/// call site (finding: `Warn` must be wired, not left `#[allow(dead_code)]`).
/// The toast must only fire once the build itself succeeded, using the
/// `descriptor_warning` captured before `outcome` moves into
/// `apply_script_build_result_with_live_reload`.
#[test]
fn build_completion_raises_a_warn_toast_for_a_descriptor_warning_on_success() {
    let build_jobs_src = include_str!("build_jobs.rs");

    assert!(
        build_jobs_src.contains("let descriptor_warning = outcome.descriptor_warning.clone();"),
        "the descriptor warning must be captured before `outcome` moves into \
         apply_script_build_result_with_live_reload"
    );

    let success_arm_start = build_jobs_src
        .find("BuildScriptsCompletion::Success { job_id, outcome } =>")
        .expect("BuildScriptsCompletion::Success arm not found");
    let success_arm_end = success_arm_start
        + build_jobs_src[success_arm_start..]
            .find("BuildScriptsCompletion::Failure")
            .expect("BuildScriptsCompletion::Failure arm not found after Success");
    let success_arm = &build_jobs_src[success_arm_start..success_arm_end];

    let succeeded_gate = success_arm
        .find("if succeeded {")
        .expect("the toast must be gated on the build having succeeded");
    let toast_pos = success_arm
        .find("push_toast(window, ToastKind::Warn, warning);")
        .expect("build_jobs.rs must raise a ToastKind::Warn toast for descriptor_warning");
    assert!(
        succeeded_gate < toast_pos,
        "the warn toast must be inside the `if succeeded` block"
    );
    assert!(
        success_arm[..toast_pos].contains("if let Some(warning) = descriptor_warning {"),
        "the warn toast must be gated on descriptor_warning being present"
    );
}

// --- Assets panel dogfood findings (E4, N18, E27, E28) -----------------------

/// INVARIANT (findings E4, N18): every place the Assets panel renders a
/// direct-child asset count -- the folder-pane tree, the list-view child-folder
/// row, and the grid-view folder tile -- must go through the shared
/// `Theme.asset-count-label` pure function so "1 asset" / "N assets" reads
/// identically everywhere, instead of three independently hand-rolled ternaries
/// (one of which, the grid tile, used to render the ungrammatical "1 assets").
#[test]
fn asset_counts_share_the_singular_plural_theme_helper() {
    let theme_src = include_str!("../../ui/theme.slint");
    let assets_src = include_str!("../../ui/panels/assets.slint");

    assert!(
        theme_src.contains("public pure function asset-count-label(count: int) -> string"),
        "Theme must expose a shared asset-count-label(count) formatter"
    );

    // All three call sites route through the shared helper.
    assert_eq!(
        assets_src.matches("Theme.asset-count-label(").count(),
        3,
        "the folder-pane row, list-view child-folder row, and grid-view folder \
         tile must all call Theme.asset-count-label"
    );

    // Tombstones: none of the old hand-rolled formats survive.
    assert!(
        !assets_src.contains("\"\\{row.asset-count}\""),
        "the folder-pane row must not hand-roll a bare-integer count anymore"
    );
    assert!(
        !assets_src.contains("\"\\{folder.asset-count}\""),
        "the list-view child-folder row must not hand-roll a bare-integer count anymore"
    );
    assert!(
        !assets_src.contains("\"\\{folder.asset-count} assets\""),
        "the grid-view folder tile must not hand-roll its own (buggy) pluralization"
    );

    // The grid tile keeps its separate zero-state "Folder" caption (not part of
    // the E4 bug); the other two rows keep their empty zero-state.
    assert!(
        assets_src.contains("Theme.asset-count-label(folder.asset-count) : \"Folder\""),
        "the grid-view folder tile must keep its zero-state \"Folder\" caption"
    );
}

/// INVARIANT (finding E27): the Assets panel's "+ Create"/background context
/// menu must group creation, import/maintenance, and view-mode as visibly
/// separate concerns, mirroring the already-correct MenuBar Assets menu
/// (main.slint). Creation entries nest under a "Create" submenu, "New Data
/// Asset" is its own nested submenu with an inline disabled hint (never a bare
/// disabled sibling item), and the grid/list toggle lives in its own "View"
/// submenu instead of sitting flat among database-maintenance actions.
#[test]
fn assets_browser_context_menu_groups_create_import_and_view_as_separate_submenus() {
    let assets_src = include_str!("../../ui/panels/assets.slint");

    assert!(
        assets_src.contains("Menu {\n                    title: \"Create\";"),
        "creation entries must nest under their own \"Create\" submenu, matching \
         the MenuBar's Assets > Create submenu"
    );
    assert!(
        assets_src.contains("Menu {\n                        title: \"New Data Asset\";"),
        "\"New Data Asset\" must be its own nested submenu (one item per \
         harvested type), not a flat disabled sibling item"
    );
    assert!(
        assets_src.contains("title: \"Run Build Scripts to add types\";\n                            enabled: false;"),
        "the empty New Data Asset submenu must explain itself, matching \
         main.slint's disabled hint instead of a bare unexplained item"
    );
    assert!(
        !assets_src.contains("title: \"New Data Asset\";\n                    enabled: false;"),
        "the old flat unexplained disabled \"New Data Asset\" item must be gone"
    );
    assert!(
        assets_src.contains("Menu {\n                    title: \"View\";"),
        "Thumbnail Grid / Dense List must move into their own \"View\" submenu, \
         separated from creation and database maintenance"
    );

    // The View submenu must come after (not interleaved with) the database
    // maintenance items, so the three concerns read top-to-bottom as separate
    // groups: Create, Import, [separator], maintenance, [separator], View.
    let maintenance_idx = assets_src
        .find("title: \"Reimport Stale Assets\";")
        .expect("Reimport Stale Assets must still be present");
    let view_idx = assets_src
        .find("Menu {\n                    title: \"View\";")
        .expect("View submenu must be present");
    assert!(
        view_idx > maintenance_idx,
        "the View submenu must come after the database-maintenance group, not \
         mixed in with it"
    );

    // No creation/maintenance/view callback was dropped in the regroup.
    for callback in [
        "EditorBridge.create-folder();",
        "EditorBridge.create-material();",
        "EditorBridge.create-shader-graph();",
        "EditorBridge.create-data-asset(type-name);",
        "EditorBridge.create-animation-clip();",
        "EditorBridge.create-timeline();",
        "EditorBridge.create-ui-document();",
        "EditorBridge.create-script();",
        "EditorBridge.create-primitive-mesh(\"cube\");",
        "EditorBridge.create-primitive-mesh(\"sphere\");",
        "EditorBridge.create-primitive-mesh(\"plane\");",
        "EditorBridge.create-primitive-mesh(\"capsule\");",
        "EditorBridge.import-asset();",
        "EditorBridge.refresh-assets();",
        "EditorBridge.reimport-stale-assets();",
        "EditorBridge.assets-list-view = false;",
        "EditorBridge.assets-list-view = true;",
    ] {
        assert!(
            assets_src.contains(callback),
            "regrouping the browser context menu must not drop the `{callback}` wire"
        );
    }
}

/// INVARIANT (finding E28, rename-on-create half): a freshly created script
/// must land with its name field focused for immediate rename, the same way
/// hierarchy's F2 inline rename works. `on_create_script` stamps a pending
/// path onto the bridge once the asset is created+revealed, and the selection
/// strip's name field steals focus the moment the just-created asset becomes
/// the live selection, then self-clears so it only fires once.
#[test]
fn create_script_stamps_a_pending_rename_path_that_the_name_field_consumes_once() {
    let bridge_src = include_str!("../../ui/bridge.slint");
    let core_src = include_str!("asset_create_actions/core.rs");
    let assets_src = include_str!("../../ui/panels/assets.slint");

    assert!(
        bridge_src.contains("in-out property <string> pending-asset-rename-path;"),
        "EditorBridge must expose a pending-asset-rename-path transient property"
    );

    assert!(
        core_src.contains("set_pending_asset_rename_path(SharedString::from(path))"),
        "on_create_script must stamp the freshly created script's path onto \
         pending-asset-rename-path after revealing it"
    );

    // A failed create must not leave the flag lingering: it would later steal
    // focus into the rename editor on an unrelated selection that happens to
    // match the never-created path. `on_create_script` must capture the
    // `run_command` result and only stamp behind the same
    // `status != EditorCommandStatus::Failed` gate `on_create_folder` and
    // `on_create_data_asset` (via `reveal_created_asset`) already use.
    let script_fn_start = core_src
        .find("bridge.on_create_script({")
        .expect("on_create_script wiring not found in core.rs");
    let script_fn_end = script_fn_start
        + core_src[script_fn_start..]
            .find("\n    });\n")
            .expect("on_create_script wiring never closes");
    let script_fn_body = &core_src[script_fn_start..script_fn_end];
    assert!(
        script_fn_body.contains("let result = run_command(&host, &window,"),
        "on_create_script must capture the run_command result instead of discarding it"
    );
    let stamp_pos = script_fn_body
        .find("set_pending_asset_rename_path(SharedString::from(path));")
        .expect("on_create_script must still stamp pending_asset_rename_path");
    let guard_pos = script_fn_body
        .rfind("if result.status != EditorCommandStatus::Failed {")
        .expect("on_create_script must gate the stamp on the create having succeeded");
    assert!(
        guard_pos < stamp_pos,
        "the success gate must wrap the pending-rename-path stamp"
    );

    assert!(
        assets_src.contains("asset-name-field := FlatField {"),
        "the selection-strip name field must have an id so a changed handler \
         can steal its focus"
    );
    assert!(
        assets_src.contains("changed commit-stamp =>")
            && assets_src.contains("EditorBridge.pending-asset-rename-path != \"\"")
            && assets_src.contains(
                "EditorBridge.selected-asset-path == EditorBridge.pending-asset-rename-path"
            )
            && assets_src.contains("asset-name-field.focus();"),
        "the name field must watch commit-stamp (bound to selected-asset-path) \
         and steal focus once the pending rename path becomes the live selection"
    );
    assert!(
        assets_src.contains("EditorBridge.pending-asset-rename-path = \"\";"),
        "the name field's changed handler must clear the pending flag so it \
         only fires once per creation"
    );
}

/// INVARIANT (finding E28, tooltip half): asset name labels that elide under
/// truncation (both the grid tile caption and the list-view row label) must
/// show the untruncated name in a hover tooltip, mirroring hierarchy.slint's
/// existing TooltipBubble-per-row pattern.
#[test]
fn asset_name_labels_show_a_full_name_tooltip_on_hover() {
    let assets_src = include_str!("../../ui/panels/assets.slint");

    assert!(
        assets_src.contains("TooltipBubble"),
        "assets.slint must import and use TooltipBubble for the truncated name labels"
    );
    assert_eq!(
        assets_src.matches("TooltipBubble {").count(),
        2,
        "exactly two TooltipBubble instances: one for the grid tile name, one \
         for the list-view row name"
    );
    assert_eq!(
        assets_src.matches("shown: grid-touch.has-hover").count(),
        1,
        "the grid tile's name tooltip must show while its tile is hovered"
    );
    assert_eq!(
        assets_src.matches("shown: list-touch.has-hover").count(),
        1,
        "the list row's name tooltip must show while its row is hovered"
    );
}

/// INVARIANT (finding E26): `FloatingPanelWindow`'s duplicated MenuBar is a
/// macOS-only concession (per-OS-window menu bars), so it must be gated on a
/// bridge flag set exactly once, from Rust, via `cfg!(target_os = "macos")` --
/// never unconditionally instantiated, and never gated by a Slint-side OS
/// check (which Slint has no portable way to express).
#[test]
fn floating_menu_bar_is_gated_to_macos() {
    let bridge_src = include_str!("../../ui/bridge.slint");
    let region_src = include_str!("../../ui/dock/region.slint");
    let dock_floating_src = include_str!("dock_floating.rs");

    assert!(
        bridge_src.contains("in property <bool> floating-menu-bar-enabled;"),
        "bridge.slint must declare the floating-menu-bar-enabled flag as an `in` property \
         (Rust sets it, Slint only reads it)"
    );
    assert!(
        region_src.contains("if EditorBridge.floating-menu-bar-enabled: MenuBar {"),
        "FloatingPanelWindow must gate its MenuBar on floating-menu-bar-enabled instead of \
         instantiating it unconditionally"
    );
    assert!(
        dock_floating_src.contains("set_floating_menu_bar_enabled(cfg!(target_os = \"macos\"))"),
        "dock_floating.rs must set the flag from cfg!(target_os = \"macos\") when showing a \
         floating panel"
    );
}

/// INVARIANT (finding E26): dragging a floating panel's own Slint-rendered tab
/// label streams through the SAME panel-drag-started/moved/dropped bridge
/// callbacks the docked tab strip uses, so MainWindow's existing drop-zone
/// hit-test can redock it on release. This only covers drags that start on the
/// tab label inside the floating window's content area, not the native OS
/// title bar (no portable way to observe that from Slint/winit today).
#[test]
fn floating_panel_tab_strip_streams_drag_back() {
    let region_src = include_str!("../../ui/dock/region.slint");

    let start = region_src
        .find("tab-drag-touch := TouchArea {")
        .expect("FloatingPanelWindow must host a drag-back TouchArea on its own tab label");
    let window_start = region_src
        .find("export component FloatingPanelWindow")
        .expect("FloatingPanelWindow must exist");
    assert!(
        start > window_start,
        "the drag-back TouchArea must live inside FloatingPanelWindow"
    );

    let end = region_src[start..]
        .find("\n                    HorizontalLayout {")
        .map(|n| start + n)
        .expect("the tab label layout must follow the drag-back TouchArea");
    let block = &region_src[start..end];

    assert!(
        block.contains("EditorBridge.panel-drag-started(root.panel-id)"),
        "the drag-back gesture must arm using this floating window's own panel-id"
    );
    assert!(
        block.contains("EditorBridge.panel-drag-moved(")
            && block.contains("EditorBridge.panel-drag-dropped("),
        "the drag-back gesture must stream moved/dropped like the docked tab strip"
    );
    assert!(
        block.contains("EditorBridge.panel-drag-panel-id == root.panel-id"),
        "moved/dropped must only fire while THIS panel is the one being dragged"
    );
}

/// A Graph node drag must retain the Slint touch area's pointer capture until
/// release. Calling the editor selection route on pointer-down synchronously
/// rebuilds the Graph row model, destroys that touch area, and leaves the grab
/// cursor looking interactive while every drag is inert.
#[test]
fn graph_node_drag_defers_refreshing_selection_until_release() {
    let panel = include_str!("../../ui/panels/graph.slint");
    let drag_start = panel
        .find("// Keep pointer-down entirely local.")
        .expect("Graph drag must document its pointer-capture boundary");
    let release = panel[drag_start..]
        .find("} else if (root.drag-node-id == node.id")
        .map(|offset| drag_start + offset)
        .expect("Graph drag must have a release branch");
    let pointer_down = &panel[drag_start..release];
    assert!(pointer_down.contains("root.drag-node-id = node.id;"));
    assert!(
        !pointer_down.contains("EditorBridge.graph-select-element("),
        "pointer-down selection refreshes the Graph rows and loses capture"
    );

    let release = &panel[release..];
    assert!(release.contains("EditorBridge.graph-move-node("));
    assert!(release.contains("EditorBridge.graph-select-element("));

    let actions = include_str!("graph_actions.rs");
    let move_handler = actions
        .find("bridge.on_graph_move_node")
        .expect("Graph move handler must be wired");
    let move_handler = &actions[move_handler..];
    let move_call = move_handler
        .find("service.move_graph_node")
        .expect("Graph move handler must commit the authored move");
    let select_call = move_handler
        .find("service.select_graph_element_by_id")
        .expect("Graph move handler must select during the same refresh");
    assert!(move_call < select_call);
}

/// INVARIANT: the node-drag preview path snaps transiently only. The moved handler
/// streams `graph-drag-preview` (which resolves grid + alignment snapping and
/// publishes the preview props) but must never commit the move or a selection --
/// committing mid-drag reprojects the row model and destroys the TouchArea's
/// pointer capture, the same failure the defer-selection invariant guards against.
/// The move is committed solely on release, and the handler itself stays
/// non-committing (no service borrow, no run_command).
#[test]
fn graph_drag_preview_snaps_transiently_without_committing() {
    let panel = include_str!("../../ui/panels/graph.slint");

    // The node-drag moved handler: from its boundary marker to the port overlay.
    // It streams the preview only; it never commits the move or a selection.
    let moved_start = panel
        .find("// Node-drag move:")
        .expect("the node drag must document its moved-handler boundary");
    let moved_end = panel[moved_start..]
        .find("// Ports sit above node drag handles.")
        .map(|offset| moved_start + offset)
        .expect("the port overlay must follow the node drag moved handler");
    let moved = &panel[moved_start..moved_end];
    assert!(
        moved.contains("EditorBridge.graph-drag-preview("),
        "the moved handler must stream the transient snap preview"
    );
    assert!(
        !moved.contains("EditorBridge.graph-move-node("),
        "the moved handler must stay transient (no move commit)"
    );
    assert!(
        !moved.contains("EditorBridge.graph-select-element("),
        "the moved handler must stay transient (no selection reprojection)"
    );

    // The preview streams from exactly one place (the moved handler) and the move
    // commits from exactly one place (the release branch).
    assert_eq!(
        panel.matches("EditorBridge.graph-drag-preview(").count(),
        1,
        "the drag preview must stream from the moved handler alone"
    );
    assert_eq!(
        panel.matches("EditorBridge.graph-move-node(").count(),
        1,
        "the node move must commit exactly once, on release"
    );

    // The handler resolves the snap through the pure query and publishes only the
    // transient preview props -- no service borrow, no committed command.
    let actions = include_str!("graph_actions.rs");
    let start = actions
        .find("bridge.on_graph_drag_preview")
        .expect("the drag-preview handler must be wired");
    let rest = &actions[start + "bridge.on_graph_drag_preview".len()..];
    let end = rest.find("bridge.on_").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        !body.contains("run_command"),
        "graph-drag-preview must not commit a command or trigger a reprojection"
    );
    assert!(
        !body.contains("service."),
        "graph-drag-preview must not borrow the editor service"
    );
    assert!(
        body.contains("graph_drag_snap_surface"),
        "graph-drag-preview must resolve the snap through the pure geometry query"
    );
    assert!(
        body.contains("set_graph_snap_authored_x") && body.contains("set_graph_guide_rows"),
        "graph-drag-preview must publish the transient snapped position and guides"
    );
}

/// Overlapping nodes must occlude cleanly: a topmost node fully covers an earlier
/// one it overlaps, instead of the occluded node's ports and property controls
/// painting through the node above. The fix renders each node's ports and property
/// rows INSIDE that node's own body subtree (integer repeaters indexing the node's
/// contiguous slice of the flat port/property models), so paint and input both
/// follow model order -- agreeing with the Rust topmost_rect_hit greatest-id rule.
/// That also makes commit 52a90eee's per-row drag-follow delta redundant: children
/// positioned node-relatively ride the body's snapped position for free.
#[test]
fn graph_node_subtrees_render_their_own_ports_and_property_rows() {
    let panel = include_str!("../../ui/panels/graph.slint");

    // The main-canvas node subtree spans from the node repeater to the alignment
    // guides that follow it (the minimap's own node repeater sits after the guides,
    // so this window excludes it).
    let node_start = panel
        .find("for node in EditorBridge.graph-node-rows: Rectangle {")
        .expect("the node repeater must be present");
    let node_end = panel[node_start..]
        .find("// Alignment guides")
        .map(|offset| node_start + offset)
        .expect("the alignment guides must follow the node subtree");
    let node_block = &panel[node_start..node_end];

    // Ports render inside the node subtree, one iteration per row of THIS node's
    // slice, indexed off node.port-start and placed node-relatively so they follow
    // the body.
    assert!(
        node_block.contains("for i in node.port-count: port-cell := Rectangle {"),
        "each node subtree must render its own ports by count"
    );
    assert!(
        node_block.contains("EditorBridge.graph-port-rows[node.port-start + i]"),
        "the port cell must index this node's contiguous graph-port-rows slice"
    );
    assert!(
        node_block.contains("(port.x - node.x)") && node_block.contains("(port.y - node.y)"),
        "ports must be positioned node-relatively so they follow the body live"
    );

    // Property rows render inside the same subtree, indexed off node.prop-start and
    // placed node-relatively.
    assert!(
        node_block.contains("for i in node.prop-count: prop-row := Rectangle {"),
        "each node subtree must render its own property rows by count"
    );
    assert!(
        node_block.contains("EditorBridge.graph-property-rows[node.prop-start + i]"),
        "the property row must index this node's contiguous graph-property-rows slice"
    );
    assert!(
        node_block.contains("(prop.x - node.x)") && node_block.contains("(prop.y - node.y)"),
        "property rows must be positioned node-relatively so they follow the body live"
    );

    // Ports are declared before the property rows so the controls paint above both
    // the ports and the full-node drag handle (declaration order == paint order).
    let port_loop = node_block
        .find("for i in node.port-count:")
        .expect("the port loop must be in the node subtree");
    let prop_loop = node_block
        .find("for i in node.prop-count:")
        .expect("the property loop must be in the node subtree");
    assert!(
        port_loop < prop_loop,
        "ports must be declared before the property rows in the node subtree"
    );

    // The restructure retires commit 52a90eee's per-row drag-follow machinery:
    // node-relative children ride the body's snapped position structurally.
    assert!(
        !panel.contains("drag-delta-sx") && !panel.contains("drag-delta-sy"),
        "the per-row drag-follow delta must be gone (children follow the body structurally)"
    );
    assert!(
        !panel.contains("drag-start-sx") && !panel.contains("drag-start-sy"),
        "the drag-start stamps that seeded the delta must be gone"
    );
}

/// The drag-to-connect gesture obeys the same capture invariant as the node
/// drag: a press on a port arms only local state, the moved handler streams the
/// preview without touching the bridge, and the connection is committed solely
/// on release. Committing (or selecting) on pointer-down would refresh the port
/// rows and destroy the source TouchArea's grab before the drag could resolve.
#[test]
fn graph_wire_drag_commits_connection_only_on_release() {
    let panel = include_str!("../../ui/panels/graph.slint");

    // Pointer-down region: from the wire-drag boundary comment to the release
    // branch. It arms the source port but must not commit or reproject.
    let down_start = panel
        .find("// Keep the wire-drag pointer-down local.")
        .expect("the wire drag must document its pointer-capture boundary");
    let up_start = panel[down_start..]
        .find("} else if (root.wire-drag-armed")
        .map(|offset| down_start + offset)
        .expect("the wire drag must have a release branch");
    let pointer_down = &panel[down_start..up_start];
    assert!(pointer_down.contains("root.wire-from-port = port.id;"));
    assert!(
        !pointer_down.contains("EditorBridge.graph-connect-ports("),
        "pointer-down must not commit a connection (it would drop pointer capture)"
    );
    assert!(
        !pointer_down.contains("EditorBridge.graph-select-element("),
        "pointer-down selection refreshes the port rows and loses capture"
    );

    // The moved handler streams the cursor only; it never crosses the bridge.
    let moved_start = panel[up_start..]
        .find("// Wire-drag move:")
        .map(|offset| up_start + offset)
        .expect("the wire drag must have a moved handler");
    let up_branch = &panel[up_start..moved_start];
    assert!(
        up_branch.contains("EditorBridge.graph-connect-ports("),
        "the release branch must commit the drag-to-connect through the service gate"
    );

    let moved_end = panel[moved_start..]
        .find("Timer {")
        .map(|offset| moved_start + offset)
        .expect("the port dwell Timer must follow the moved handler");
    let moved = &panel[moved_start..moved_end];
    assert!(
        !moved.contains("EditorBridge.graph-connect-ports("),
        "the moved handler must stay transient (no connection commit)"
    );
    assert!(
        !moved.contains("EditorBridge.graph-select-element("),
        "the moved handler must stay transient (no selection reprojection)"
    );
}

/// Drag-to-connect commits only when the Slint-side compatibility gate accepts
/// the drop target. Dropping a wire on an incompatible port (a type/topology
/// mismatch -- e.g. a color output onto a float input) must NOT cross the
/// bridge: it stamps the transient wire-reject-port-id flash and commits
/// nothing, closing the silent-rejection gap. Capacity and other service-side
/// refusals stay silent by design -- only the mismatch the Slint side can
/// already see (mirrored from the preview's wire-compatible tint) is flashed.
#[test]
fn graph_wire_drag_gates_connect_on_compatibility_and_flashes_rejects() {
    let panel = include_str!("../../ui/panels/graph.slint");

    // Bound the scan to the drag-to-connect release sub-branch: from its marker
    // comment to the sub-threshold (click-then-click) release branch.
    let start = panel
        .find("// Drag-to-connect resolves against the port")
        .expect("the drag-to-connect release branch must document its gate");
    let end = panel[start..]
        .find("} else if (event.kind == PointerEventKind.up) {")
        .map(|offset| start + offset)
        .expect("the sub-threshold release branch must follow the drag-to-connect one");
    let region = &panel[start..end];

    // The connect crosses the bridge exactly once in this branch, and only from
    // behind the compatibility gate -- never on an unconditional port drop.
    assert_eq!(
        region.matches("EditorBridge.graph-connect-ports(").count(),
        1,
        "the drag-to-connect branch must commit at most one connection"
    );
    let gate = region
        .find("if (root.wire-hover-compatible) {")
        .expect("the connect must sit behind the wire-hover-compatible gate");
    let connect = region
        .find("EditorBridge.graph-connect-ports(")
        .expect("the drag-to-connect branch must commit through the service gate");
    assert!(
        gate < connect,
        "graph-connect-ports must be gated by the compatibility check, not fire on any port drop"
    );

    // The reject branch is purely local feedback: it stamps the transient flash
    // id on the dropped port and touches nothing on the bridge (no commit, no
    // reprojection, no hit-test) -- the whole point of a Slint-local fix.
    let reject_start = region
        .find("} else if (root.wire-hover-port-id != \"\"")
        .expect("an incompatible drop must have a reject branch");
    let reject = &region[reject_start..];
    assert!(
        reject.contains("root.wire-reject-port-id = root.wire-hover-port-id;"),
        "the reject branch must arm the transient flash on the dropped port"
    );
    assert!(
        !reject.contains("EditorBridge"),
        "the reject branch must stay Slint-local -- no bridge calls on an incompatible drop"
    );

    // The flash is transient (a timer clears wire-reject-port-id so the ring is a
    // brief pulse) and rendered as a ring in the theme error token.
    assert!(
        panel.contains("triggered => { root.wire-reject-port-id = \"\"; }"),
        "a timer must clear the transient reject flash"
    );
    assert!(
        panel.contains("self.wire-rejected ? Theme.error-text"),
        "a rejected port must ring in the theme error token"
    );
}

/// The marquee gesture obeys the same capture invariant as the node and wire
/// drags: a press over empty canvas arms only local state, the moved handler
/// tracks the band without crossing the bridge, and the set selection is
/// committed solely on release. Committing on pointer-down (or during the drag)
/// would reproject the graph rows and destroy nav's pointer capture before the
/// band could resolve.
#[test]
fn graph_marquee_commits_selection_only_on_release() {
    let panel = include_str!("../../ui/panels/graph.slint");

    // Pointer-down region: the down-target disambiguation arms the marquee, but
    // must not commit or reproject. Bounded to nav's pointer-up branch.
    let down_start = panel
        .find("// Down-target disambiguation:")
        .expect("the marquee must document its down-target disambiguation");
    let up_start = panel[down_start..]
        .find("} else if (event.kind == PointerEventKind.up")
        .map(|offset| down_start + offset)
        .expect("nav must have a pointer-up branch");
    let pointer_down = &panel[down_start..up_start];
    assert!(pointer_down.contains("root.marquee-armed = true;"));
    assert!(
        !pointer_down.contains("EditorBridge.graph-marquee-select("),
        "pointer-down must not commit the marquee (it would drop pointer capture)"
    );

    // Release region: from the marquee-release marker to the idle-move branch. It
    // is the sole site of the graph-marquee-select commit.
    let release_start = panel
        .find("// Marquee release:")
        .expect("the marquee must document its release branch");
    let release_end = panel[release_start..]
        .find("} else if (event.kind == PointerEventKind.move)")
        .map(|offset| release_start + offset)
        .expect("the pointer-up branch must precede the idle-move branch");
    let release = &panel[release_start..release_end];
    assert!(
        release.contains("EditorBridge.graph-marquee-select("),
        "the release branch must commit the set selection through the service gate"
    );

    // Moved region: from the marquee-drag marker to the scroll-event handler. It
    // tracks the band only; it never crosses the bridge.
    let moved_start = panel
        .find("// Marquee drag:")
        .expect("the marquee must have a moved handler");
    let moved_end = panel[moved_start..]
        .find("scroll-event(event) => {")
        .map(|offset| moved_start + offset)
        .expect("the scroll-event handler must follow the marquee drag branch");
    let moved = &panel[moved_start..moved_end];
    assert!(
        !moved.contains("EditorBridge.graph-marquee-select("),
        "the moved handler must stay transient (no selection commit)"
    );

    // The panel invokes graph-marquee-select exactly once: on release.
    assert_eq!(
        panel.matches("EditorBridge.graph-marquee-select(").count(),
        1,
        "the marquee must commit exactly once, on release"
    );

    // The handler classifies the band with the pure geometry query and commits a
    // single set-selection transaction.
    let actions = include_str!("graph_actions.rs");
    let handler = actions
        .find("bridge.on_graph_marquee_select")
        .expect("the marquee handler must be wired");
    let rest = &actions[handler + "bridge.on_graph_marquee_select".len()..];
    let end = rest.find("bridge.on_").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        body.contains("graph_elements_in_rect_surface"),
        "the marquee handler must classify the band through the pure geometry query"
    );
    assert!(
        body.contains("service.select_graph_elements"),
        "the marquee handler must commit the set selection through the service"
    );
}

/// INVARIANT: the graph-hit-test handler is a transient hover query. It must
/// publish the hover props (kind/id + the hovered wire id) WITHOUT committing an
/// editor command or reprojecting -- a `run_command` here would rebuild the row
/// model on every idle pointer move and destroy pointer capture mid-gesture, the
/// same failure the drag-invariant guards against.
#[test]
fn graph_hit_test_handler_publishes_hover_without_committing() {
    let actions = include_str!("graph_actions.rs");
    let start = actions
        .find("bridge.on_graph_hit_test")
        .expect("graph-hit-test handler must be wired");
    // Bound the scan to this handler: end at the next callback wiring (or EOF).
    let rest = &actions[start + "bridge.on_graph_hit_test".len()..];
    let end = rest.find("bridge.on_").unwrap_or(rest.len());
    let body = &rest[..end];

    assert!(
        !body.contains("run_command"),
        "graph-hit-test must not commit a command or trigger a reprojection"
    );
    assert!(
        body.contains("graph_hit_at_surface"),
        "graph-hit-test must classify the point through the pure hit-test query"
    );
    assert!(
        body.contains("set_graph_hover_kind") && body.contains("set_graph_hover_id"),
        "graph-hit-test must publish the transient hover kind/id"
    );
    assert!(
        body.contains("set_graph_hovered_wire_id"),
        "graph-hit-test must drive the hovered wire id from the edge hit"
    );
}

/// Build a live service with an open single-node graph whose node carries the
/// given properties, and return the node id. Mirrors `open_graph_pan_fixture` but
/// seeds real authored properties so the native node-body commit path can be
/// driven against them.
fn open_graph_property_fixture(
    filename: &str,
    node_props: &[(&str, acacia_graph::GraphValue)],
) -> (EditorService, tempfile::TempDir, acacia_graph::NodeId) {
    use acacia_graph::{
        descriptor, GraphDocument, GraphId, GraphNode, GraphSourceDocument, NodeId,
    };

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut service, _project) = EditorService::create_project(&project_dir, None).unwrap();
    let rel = format!("assets/graphs/{filename}.acaciadata");
    let source_file = project_dir.join(&rel);
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let node_id = NodeId::new();
    let mut node = GraphNode {
        id: node_id,
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: 1,
        position: [40.0, 40.0],
        authored_size: Some([200.0, 120.0]),
        parent: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    for (key, value) in node_props {
        node.properties
            .insert(descriptor(key).unwrap().key, value.clone());
    }
    let mut document =
        GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    document.nodes.push(node);
    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source_file, canonical.source_bytes()).unwrap();

    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == rel)
        .expect("the graph source must register as an asset")
        .id
        .clone();
    service.select_asset(&asset_id);
    assert!(
        service.graph_snapshot().is_some(),
        "selecting the graph asset must open a session"
    );
    (service, temp, node_id)
}

/// Read a node's current authored property value from the live snapshot.
fn graph_node_property(
    service: &EditorService,
    node: acacia_graph::NodeId,
    property: &str,
) -> acacia_graph::GraphValue {
    let snapshot = service.graph_snapshot().unwrap();
    snapshot
        .document
        .node(node)
        .expect("the fixture node must be present")
        .properties
        .get(&acacia_graph::descriptor(property).unwrap().key)
        .expect("the property must be authored")
        .clone()
}

/// The native node-body commit callback (`graph-commit-property`) routes by the
/// component sign to the two by-text setters: a negative component is a whole-value
/// edit, a non-negative component splices a single channel. Driving the extracted
/// router against a live service proves both arms land the intended transaction on
/// the intended shape -- the same router the raster html-pointer/-key branches now
/// share, so the two input worlds are one code path.
#[test]
fn graph_commit_property_routes_by_component_sign() {
    use acacia_graph::GraphValue;

    let (mut service, _temp, node) = open_graph_property_fixture(
        "commit",
        &[
            ("test.editor.scalar", GraphValue::F64(0.5)),
            ("test.editor.vec3", GraphValue::Vec3([1.0, 2.0, 3.0])),
        ],
    );
    let node = node.to_string();

    // component < 0 -> whole-value setter (set_graph_node_property_by_text).
    let result = super::graph_actions::commit_graph_property_by_component(
        &mut service,
        &node,
        "test.editor.scalar",
        -1,
        "0.75",
    );
    assert!(
        result.is_success(),
        "the scalar whole-value commit must land"
    );
    assert_eq!(
        graph_node_property(&service, node.parse().unwrap(), "test.editor.scalar"),
        GraphValue::F64(0.75)
    );

    // component >= 0 -> per-channel setter (set_graph_node_property_component_by_text).
    // Only channel 1 changes; the others are supplied unchanged. If this routed to
    // the whole-value setter instead, parsing "9" as a 3-component Vec3 would fail
    // and the value would not change -- so [1, 9, 3] proves the per-channel route.
    let result = super::graph_actions::commit_graph_property_by_component(
        &mut service,
        &node,
        "test.editor.vec3",
        1,
        "9",
    );
    assert!(result.is_success(), "the per-channel commit must land");
    assert_eq!(
        graph_node_property(&service, node.parse().unwrap(), "test.editor.vec3"),
        GraphValue::Vec3([1.0, 9.0, 3.0])
    );
}

/// The native enum button callback (`graph-open-enum`) runs the pure option query
/// and opens the existing enum popover anchored at the passed surface point -- it
/// never commits (the single transaction is the row select that follows). The live
/// arm proves the query the handler runs yields options for an authored enum; the
/// scan arm proves the handler wiring (query -> non-empty -> open at the anchor,
/// no run_command).
#[test]
fn graph_open_enum_handler_queries_options_and_opens_popover() {
    use acacia_graph::{descriptor, GraphValue};

    // Live: the query the handler runs returns the enum's options (at least the
    // node's current value, flagged selected).
    let (service, _temp, node) = open_graph_property_fixture(
        "enum",
        &[(
            "test.editor.mode",
            GraphValue::Enum(descriptor("test.editor.mode.linear").unwrap().key),
        )],
    );
    let options = service.graph_node_property_options(&node.to_string(), "test.editor.mode");
    assert!(
        options.iter().any(|option| option.selected),
        "the option query must surface the node's current enum value"
    );

    // Scan: the handler is a non-committing query-then-open, anchored at the passed
    // surface coords.
    let actions = include_str!("graph_actions.rs");
    let start = actions
        .find("bridge.on_graph_open_enum")
        .expect("graph-open-enum handler must be wired");
    let rest = &actions[start + "bridge.on_graph_open_enum".len()..];
    let end = rest.find("bridge.on_").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        body.contains("graph_node_property_options"),
        "graph-open-enum must query the option set through the pure read-only query"
    );
    assert!(
        body.contains("open_graph_enum_popover") && body.contains("[surface_x, surface_y]"),
        "graph-open-enum must open the popover anchored at the passed surface point"
    );
    assert!(
        !body.contains("run_command"),
        "graph-open-enum must not commit (the row select is the sole transaction)"
    );
}

/// INVARIANT: the nav TouchArea records a group/note/edge press purely locally and
/// commits the selection only on an un-dragged release -- the same capture
/// invariant the node drag and marquee hold. Native rendering is the panel's only
/// pipeline, so the HTML raster pointer/key path and its frame-ready gate are gone.
#[test]
fn graph_native_nav_selects_group_note_edge_only_on_release() {
    let panel = include_str!("../../ui/panels/graph.slint");

    // The down branch records the classified target locally: it must not commit a
    // selection on press. Bounded to nav's pointer-up branch.
    let native_down = panel
        .find("// Group/note/edge press: record the classified target")
        .expect("the nav down handler must document its group/note/edge branch");
    let native_down_end = panel[native_down..]
        .find("} else if (event.kind == PointerEventKind.up")
        .map(|offset| native_down + offset)
        .expect("the down branch must precede the pointer-up branch");
    let down = &panel[native_down..native_down_end];
    assert!(
        down.contains("root.native-down-kind = EditorBridge.graph-hover-kind;"),
        "the down branch must record the classified target locally"
    );
    assert!(
        !down.contains("EditorBridge.graph-select-element("),
        "the down branch must not commit a selection on press"
    );

    // The release branch: it is the sole site of the group/note/edge selection.
    let native_up = panel
        .find("// Group/note/edge release:")
        .expect("the nav up handler must document its release branch");
    let native_up_end = panel[native_up..]
        .find("} else if (event.kind == PointerEventKind.move)")
        .map(|offset| native_up + offset)
        .expect("the release branch must precede the idle-move branch");
    let up = &panel[native_up..native_up_end];
    assert!(
        up.contains("EditorBridge.graph-select-element(")
            && up.contains("root.native-down-kind")
            && up.contains("event.modifiers.shift"),
        "the release must fire the additive-aware selection from the recorded target"
    );
    assert!(
        up.contains("event.kind == PointerEventKind.up") && up.contains("!root.native-down-moved"),
        "the selection must fire only on an un-dragged up (the capture invariant)"
    );

    // The HTML raster pointer/key path and its frame-ready gate are gone: native
    // rendering is the panel's only pipeline.
    assert!(
        !panel.contains("EditorBridge.graph-html-pointer("),
        "the raster pointer dispatch must be gone"
    );
    assert!(
        !panel.contains("EditorBridge.graph-html-key("),
        "the raster key dispatch must be gone"
    );
    assert!(
        !panel.contains("graph-frame-ready"),
        "the frame-ready gate must be gone"
    );
}

/// INVARIANT: the create popover's search is a transient re-projection, and node
/// creation still routes solely through the existing create-node commit path.
///
/// Typing into the search field drives `graph-create-filter-changed`, whose Rust
/// handler must only re-rank the cached source options into the popover row model
/// (`refresh_graph_create_rows`) -- never `run_command`, never a service borrow.
/// A `run_command` here would rebuild the graph row model on every keystroke and
/// reproject the surface mid-popover. Every create route (a row click and the
/// Enter/`+` fallback) must funnel through `create-node`, which is the sole caller
/// of `EditorBridge.graph-create-node`, so the search adds no second commit path.
#[test]
fn graph_create_search_filters_transiently_and_creates_through_the_existing_path() {
    let actions = include_str!("graph_actions.rs");
    let start = actions
        .find("bridge.on_graph_create_filter_changed")
        .expect("the create-filter handler must be wired");
    // Bound the scan to this handler: end at the next callback wiring.
    let rest = &actions[start + "bridge.on_graph_create_filter_changed".len()..];
    let end = rest.find("bridge.on_").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        !body.contains("run_command"),
        "graph-create-filter-changed must not commit a command or trigger a reprojection"
    );
    assert!(
        !body.contains("service."),
        "graph-create-filter-changed must not borrow the editor service (it re-ranks \
             the cached source, not a fresh query)"
    );
    assert!(
        body.contains("set_graph_create_filter") && body.contains("refresh_graph_create_rows"),
        "graph-create-filter-changed must store the filter and re-rank the popover rows"
    );

    // The re-rank runs through the pure, unit-tested ranking function, and the
    // source is cached rather than re-borrowed per keystroke.
    let surface = include_str!("graph_surface.rs");
    assert!(
        surface.contains("rank_graph_create_options"),
        "the popover rows must be ranked through the pure graph_projection helper"
    );
    assert!(
        surface.contains("GRAPH_CREATE_SOURCE"),
        "the unfiltered create options must be cached shell-side for the filter to re-rank"
    );

    // Every creation path goes through create-node, the single caller of the
    // existing graph-create-node commit. Enter routes via create-highlighted, and
    // the search field only ever fires the transient filter callback.
    let panel = include_str!("../../ui/panels/graph.slint");
    assert_eq!(
        panel.matches("EditorBridge.graph-create-node(").count(),
        1,
        "node creation must commit through exactly one graph-create-node call site"
    );
    assert!(
        panel.contains("EditorBridge.graph-create-filter-changed(value)"),
        "typing must drive the live filter through graph-create-filter-changed"
    );
    assert!(
        panel.contains("root.create-highlighted()"),
        "Enter in the search field must create the highlighted entry"
    );
    // The search field never opens a parallel create path: its accept handler
    // delegates to create-highlighted, which calls create-node like a row click.
    let field_start = panel
        .find("search-field := FlatField")
        .expect("the popover must host the search field");
    let field = &panel[field_start..];
    assert!(
        !field[..field.find("FlatButton").unwrap_or(field.len())]
            .contains("EditorBridge.graph-create-node("),
        "the search field must not commit a node directly -- it routes through create-node"
    );
}

/// INVARIANT: every graph create/enum popover close site re-homes window focus.
/// Both popovers grab keyboard focus on open -- the create popover's search
/// FlatField calls set-text-focus(true), latching the shared text-input-focused
/// gate, and the enum popover's enum-nav FocusScope takes focus. Closing tears the
/// focused element down before its deferred `changed has-focus` blur can run, so
/// the FlatField's set-text-focus(false) + restore-root-focus() never fire: the
/// gate latches true (menu accelerators die) and window focus parks on the
/// destroyed element (the F/Space/Delete canvas keys go dead), until the user
/// focuses and blurs some other real field. Each close site must therefore
/// re-home the window root -- `EditorBridge.focus-window-root()` in Slint, or
/// `window.invoke_give_root_focus()` for the Rust-owned enum close -- so the root
/// scope's `changed has-focus` clears the gate, mirroring the inspector's
/// reference/component pickers.
///
/// The window root itself handles no keys, so a re-home alone parks focus dead on
/// it: the canvas F/Space/Delete keys stay unresponsive until the next click. Every
/// Slint-side close site therefore PAIRS the re-home with a canvas-refocus pulse, in
/// that order -- `focus-window-root()` first to clear the latch / re-arm the chain,
/// then a `root.canvas-refocus-request += 1;` bump. The canvas FocusScope
/// (`focus-scope`) is scoped to the `canvas` subtree and cannot be named from these
/// root-level close handlers, so the sites cannot call `focus-scope.focus()` directly;
/// they bump the root pulse instead, and a Timer beside the FocusScope (armed while
/// request != served) calls focus-scope.focus() and stamps the counter served,
/// handing key focus back to the canvas so the shortcuts stay live after the close.
/// The Timer is load-bearing: a `changed` callback on a mirror property was tried
/// first and never fired live -- nothing read the mirror, and Slint evaluates
/// bindings lazily, so the bump never propagated. The Timer's `running` binding is
/// what keeps the pulse observed. The sole exception is the canvas FocusScope's own
/// Escape branch: it fires only while that live scope holds focus, so it must NOT
/// re-home (that would merely steal canvas focus). The Rust-owned enum-select close
/// cannot reach the pulse either, so it re-homes only.
#[test]
fn graph_popover_close_paths_restore_window_focus() {
    let panel = include_str!("../../ui/panels/graph.slint");

    // Slice of `src` from the first `start_anchor` to the next `end_anchor`.
    fn between<'a>(src: &'a str, start_anchor: &str, end_anchor: &str) -> &'a str {
        let start = src
            .find(start_anchor)
            .unwrap_or_else(|| panic!("graph.slint: anchor not found: `{start_anchor}`"));
        let tail = &src[start..];
        let end = tail.find(end_anchor).unwrap_or_else(|| {
            panic!("graph.slint: `{end_anchor}` not found after `{start_anchor}`")
        });
        &tail[..end]
    }

    // A Slint-side close site must re-home the window root and THEN return key focus
    // to the canvas scope -- `focus-window-root()` before the `canvas-refocus-request`
    // bump -- or the canvas keys park dead on the keyless window root after the close.
    // The close sites live at the panel root, outside the `canvas` subtree, so they
    // cannot name the canvas-scoped `focus-scope` directly; they bump the root refocus
    // pulse instead, which the canvas FocusScope mirrors and reacts to with self.focus().
    fn returns_key_focus_to_canvas(site: &str, label: &str) {
        let rehome = site
            .find("EditorBridge.focus-window-root();")
            .unwrap_or_else(|| {
                panic!("{label} must re-home the window root via EditorBridge.focus-window-root()")
            });
        let refocus = site
            .find("root.canvas-refocus-request += 1;")
            .unwrap_or_else(|| {
                panic!(
                    "{label} must return key focus to the canvas by bumping \
                 root.canvas-refocus-request so F/Space/Delete stay live after the close"
                )
            });
        assert!(
            rehome < refocus,
            "{label} must call focus-window-root() BEFORE bumping canvas-refocus-request -- \
             re-home the root to clear the latch, then pulse key focus back to the canvas"
        );
    }

    // The shared indirection: `focus-scope` is scoped to the `canvas` subtree, so the
    // root-level close sites cannot name it. They bump the root `canvas-refocus-request`
    // pulse; a Timer beside the FocusScope runs while the bump is unserved, reclaims
    // key focus for the canvas, and stamps the counter served. NOT a `changed` mirror:
    // that variant never fired live because nothing observed the lazily-bound mirror.
    assert!(
        panel.contains("property <int> canvas-refocus-request:"),
        "graph.slint must declare the canvas-refocus-request pulse the close sites bump"
    );
    assert!(
        panel.contains("property <int> canvas-refocus-served:"),
        "graph.slint must declare the canvas-refocus-served stamp the pulse Timer writes"
    );
    let refocus_serve = between(
        panel,
        "running: root.canvas-refocus-request != root.canvas-refocus-served;",
        "}",
    );
    assert!(
        refocus_serve.contains("root.canvas-refocus-served = root.canvas-refocus-request;")
            && refocus_serve.contains("focus-scope.focus();"),
        "the refocus Timer must stamp the pulse served and hand key focus to focus-scope"
    );

    // (1) create-node(kind): the row-click / `+` button / Enter commit path closes
    // the popover, destroying the focused search FlatField.
    let create_node = between(
        panel,
        "function create-node(kind: string) {",
        "// Commit the highlighted palette entry",
    );
    assert!(
        create_node.contains("root.create-open = false;"),
        "create-node must close the create popover"
    );
    assert!(
        create_node.contains("EditorBridge.focus-window-root();"),
        "create-node must re-home window focus after closing -- the destroyed search \
             FlatField never blurs, so text-input-focused would latch true"
    );
    returns_key_focus_to_canvas(create_node, "create-node");

    // The search field block hosts the open path and the cancelled (Escape) close.
    let search_field = between(panel, "search-field := FlatField", "FlatButton {");
    // Open path: park the window root BEFORE self.focus() so a stale latch from a
    // previous surface cannot survive the open (inspector picker precedent).
    let focus_at = search_field
        .find("self.focus();")
        .expect("the search field init must focus the field");
    assert!(
        search_field[..focus_at].contains("EditorBridge.focus-window-root();"),
        "the search field init must park the window root before self.focus()"
    );
    // (3) cancelled: Escape while the popover is open closes through this handler.
    let cancelled_at = search_field
        .find("cancelled => {")
        .expect("the search field must wire a cancelled handler");
    let cancelled = &search_field[cancelled_at..];
    let cancelled = &cancelled[..cancelled
        .find('}')
        .expect("the cancelled handler must be brace-closed")];
    assert!(
        cancelled.contains("root.create-open = false;")
            && cancelled.contains("EditorBridge.focus-window-root();"),
        "the search field cancelled handler must re-home window focus on close"
    );
    returns_key_focus_to_canvas(cancelled, "the search field cancelled handler");

    // (4a) create scrim: a click outside the create popover closes it. Mirrors the
    // enum scrim -- a full-size TouchArea sitting BEFORE the popover Rectangle (the
    // top-most sibling wins hit-testing, so the popover paints over it and absorbs
    // its own clicks), re-homing window focus so the destroyed search field cannot
    // latch text-input-focused.
    let create_block = between(
        panel,
        "if root.create-open: Rectangle {",
        "// Enum-value dropdown.",
    );
    let create_scrim_at = create_block
        .find("Full-panel scrim:")
        .expect("the create popover must carry a full-panel click-outside scrim");
    let create_popover_at = create_block
        .find("clip: true;")
        .expect("the create popover Rectangle must clip");
    assert!(
        create_scrim_at < create_popover_at,
        "the create scrim TouchArea must precede the popover Rectangle"
    );
    let create_scrim = &create_block[create_scrim_at..create_popover_at];
    assert!(
        create_scrim.contains("TouchArea {") && create_scrim.contains("width: 100%;"),
        "the create scrim must be a full-size TouchArea"
    );
    assert!(
        create_scrim.contains("root.create-open = false;")
            && create_scrim.contains("EditorBridge.focus-window-root();"),
        "the create scrim's click-outside close must pair create-open = false with a \
             window-root re-home (the search field never blurs, so text-input-focused \
             would latch true)"
    );
    returns_key_focus_to_canvas(create_scrim, "the create scrim's click-outside close");

    // (4b) enum scrim: a click outside the enum popover closes it (the enum-nav
    // FocusScope holds focus, so it too parks on nothing without a re-home).
    let enum_scrim = between(
        panel,
        "if EditorBridge.graph-enum-field-open: Rectangle {",
        "enum-nav := FocusScope",
    );
    assert!(
        enum_scrim.contains("EditorBridge.graph-enum-field-open = false;")
            && enum_scrim.contains("EditorBridge.focus-window-root();"),
        "the enum scrim's click-outside close must re-home window focus"
    );
    returns_key_focus_to_canvas(enum_scrim, "the enum scrim's click-outside close");

    // (5) enum-nav Escape branch: bounded to the enum-nav FocusScope, above its rows.
    let enum_nav = between(
        panel,
        "enum-nav := FocusScope {",
        "for option[index] in EditorBridge.graph-enum-field-rows:",
    );
    let esc_at = enum_nav
        .find("event.text == Key.Escape")
        .expect("enum-nav must handle Escape");
    let enum_escape = &enum_nav[esc_at..];
    let enum_escape = &enum_escape[..enum_escape
        .find("return accept;")
        .expect("the enum-nav Escape branch must return accept")];
    assert!(
        enum_escape.contains("EditorBridge.graph-enum-field-open = false;")
            && enum_escape.contains("EditorBridge.focus-window-root();"),
        "the enum-nav Escape close must re-home window focus"
    );
    returns_key_focus_to_canvas(enum_escape, "the enum-nav Escape close");

    // Documented exception: the canvas FocusScope's Escape branch fires only while
    // that live scope holds focus, so it must NOT re-home (that would steal canvas
    // focus and break the F/Space/Delete keys after clearing a pending port).
    let canvas_scope = between(
        panel,
        "focus-scope := FocusScope {",
        "// Background navigation.",
    );
    let canvas_esc_at = canvas_scope
        .find("event.text == Key.Escape")
        .expect("the canvas FocusScope must handle Escape");
    let canvas_escape = &canvas_scope[canvas_esc_at..];
    let canvas_escape = &canvas_escape[..canvas_escape
        .find("accept")
        .expect("the canvas Escape branch must accept")];
    assert!(
        canvas_escape.contains("root.create-open = false;"),
        "the canvas Escape branch is still a create-popover close site"
    );
    assert!(
        !canvas_escape.contains("focus-window-root"),
        "the canvas Escape branch must NOT re-home the window root -- it keeps focus \
             on the live canvas scope"
    );

    // (6) Rust-owned enum close: graph-enum-field-select closes the popover for BOTH
    // the row click and the keyboard Enter path, so the re-home lands here (once) and
    // covers both. It must run after the close and before the commit reprojects.
    let actions = include_str!("graph_actions.rs");
    let close_at = actions
        .find("bridge.set_graph_enum_field_open(false);")
        .expect("the enum-select handler must close the popover");
    let after_close = &actions[close_at..];
    let commit_at = after_close
        .find("run_command")
        .expect("the enum-select handler must commit through run_command");
    assert!(
        after_close[..commit_at].contains("window.invoke_give_root_focus()"),
        "the enum-select handler must re-home window focus after closing the popover \
             (covers the row-click AND keyboard-Enter close routes)"
    );
}

/// The Graph context menus must reach every disconnect action: the revived
/// `graph-disconnect-edge` (Delete Wire) plus the two new node/port disconnect
/// callbacks. The right-button release path must gate menu opening on the
/// `pan-moved` flag so a right-DRAG still pans (Unreal-style) while a right
/// click that did not cross the threshold opens the matching menu.
#[test]
fn graph_context_menus_wire_disconnect_actions_and_guard_the_pan_drag() {
    let panel = include_str!("../../ui/panels/graph.slint");

    for callback in [
        "graph-disconnect-edge",
        "graph-node-disconnect-all",
        "graph-port-disconnect",
    ] {
        assert!(
            panel.contains(callback),
            "graph.slint must invoke `{callback}` from a context menu"
        );
    }
    for menu in ["canvas-ctx", "node-ctx", "wire-ctx", "port-ctx"] {
        assert!(
            panel.contains(&format!("{menu} := ContextMenuArea")),
            "graph.slint must declare the `{menu}` context menu"
        );
    }

    // Right-button release opens a menu only when the press did NOT cross the
    // pan threshold; a right-DRAG (pan-moved) keeps panning.
    let pan_end = panel
        .find("root.pan-active = false;")
        .expect("nav pointer-up must end the pan gesture");
    let open = panel[pan_end..]
        .find("root.open-context-menu(")
        .map(|offset| pan_end + offset)
        .expect("the pointer-up branch must open the context menu");
    let guard = &panel[pan_end..open];
    assert!(
        guard.contains("PointerEventButton.right"),
        "only a right-button release opens a context menu"
    );
    assert!(
        guard.contains("!root.pan-moved"),
        "the menu must be gated on the pan-moved flag so a right-drag still pans"
    );

    // Both new callbacks are wired to their disconnect service methods.
    let actions = include_str!("graph_actions.rs");
    assert!(actions.contains("on_graph_node_disconnect_all"));
    assert!(actions.contains("service.disconnect_graph_node_edges"));
    assert!(actions.contains("on_graph_port_disconnect"));
    assert!(actions.contains("service.disconnect_graph_port_edges"));
}

/// Commit 15: the Graph context menus gain clipboard actions. The canvas menu
/// gains Paste (enabled on stored clipboard state, pasting at the recorded
/// right-click point converted to surface space), and the node menu gains Copy
/// and Duplicate on the current selection. The canvas FocusScope publishes the
/// active-edit-context signal the shared Edit menu reads.
#[test]
fn graph_context_menus_add_clipboard_actions_and_publish_edit_context() {
    let panel = include_str!("../../ui/panels/graph.slint");

    // The canvas menu's Paste sits inside `canvas-ctx`, enables on the mirrored
    // clipboard flag, and pastes at the recorded menu anchor converted to surface
    // space (the same pan/zoom maths the create anchor uses).
    let canvas_pos = panel
        .find("canvas-ctx := ContextMenuArea")
        .expect("graph.slint must declare the canvas-ctx menu");
    let node_pos = panel
        .find("node-ctx := ContextMenuArea")
        .expect("graph.slint must declare the node-ctx menu");
    let canvas_menu = &panel[canvas_pos..node_pos];
    assert!(
        canvas_menu.contains("title: \"Paste\";")
            && canvas_menu.contains("enabled: EditorBridge.graph-clipboard-has-fragment;")
            && canvas_menu.contains("EditorBridge.graph-paste("),
        "the canvas menu must offer a clipboard-gated Paste at the right-click point"
    );
    assert!(
        canvas_menu.contains("(root.menu-anchor-x - root.pan-x) / root.zoom / 1px"),
        "canvas Paste must convert the recorded menu anchor to surface space"
    );

    // The node menu's Copy and Duplicate act on the current selection.
    let wire_pos = panel
        .find("wire-ctx := ContextMenuArea")
        .expect("graph.slint must declare the wire-ctx menu");
    let node_menu = &panel[node_pos..wire_pos];
    assert!(
        node_menu.contains("title: \"Copy\";") && node_menu.contains("EditorBridge.graph-copy()"),
        "the node menu must offer Copy on the current selection"
    );
    assert!(
        node_menu.contains("title: \"Duplicate\";")
            && node_menu.contains("EditorBridge.graph-duplicate()"),
        "the node menu must offer Duplicate on the current selection"
    );

    // The canvas FocusScope publishes the active-edit-context signal so the
    // shared Edit-menu items can route to the graph callbacks.
    assert!(
        panel.contains("changed has-focus =>")
            && panel.contains("EditorBridge.graph-edit-context-active = self.has-focus;"),
        "the canvas FocusScope must publish graph-edit-context-active from its focus"
    );
}

/// Commit 15: the Graph clipboard actions must reach their service methods from
/// exactly one hand-wired handler each, and copy/duplicate must re-publish the
/// clipboard availability flag so Paste enablement never drifts.
#[test]
fn graph_clipboard_handlers_route_to_service_methods_once() {
    let actions = include_str!("graph_actions.rs");

    for handler in ["on_graph_copy", "on_graph_paste", "on_graph_duplicate"] {
        assert_eq!(
            actions.matches(&format!("bridge.{handler}(")).count(),
            1,
            "`{handler}` must be wired exactly once"
        );
    }

    // Copy captures the selection and re-publishes the clipboard flag.
    let copy = &actions[actions.find("bridge.on_graph_copy(").unwrap()
        ..actions.find("bridge.on_graph_paste(").unwrap()];
    assert!(copy.contains("service.copy_graph_selection()"));
    assert!(copy.contains("set_graph_clipboard_has_fragment"));

    // Paste derives the offset from the clipboard bounds, then commits the paste.
    let paste = &actions[actions.find("bridge.on_graph_paste(").unwrap()
        ..actions.find("bridge.on_graph_duplicate(").unwrap()];
    let bounds_call = paste
        .find("graph_clipboard_bounds()")
        .expect("paste must read the clipboard bounds to place the fragment");
    let paste_call = paste
        .find("paste_graph_clipboard(offset)")
        .expect("paste must commit through paste_graph_clipboard");
    assert!(
        bounds_call < paste_call,
        "paste must resolve the offset before committing"
    );

    // Duplicate uses the fixed [40,40] nudge and re-publishes the clipboard flag.
    let duplicate = &actions[actions.find("bridge.on_graph_duplicate(").unwrap()..];
    assert!(duplicate.contains("service.duplicate_graph_selection([40.0, 40.0])"));
    assert!(duplicate.contains("set_graph_clipboard_has_fragment"));
}

/// Commit 15: the Edit menu's Graph Copy/Paste/Duplicate must be wired
/// IDENTICALLY in BOTH verbatim MenuBar copies (main.slint and the floating
/// dock/region.slint). Copy/Paste appear only in the Graph edit context and
/// route to the graph callbacks; Paste enables on stored clipboard state; the
/// shared Duplicate branches to the graph route when the canvas is active while
/// keeping its exact node behavior otherwise.
#[test]
fn graph_clipboard_edit_menu_items_are_wired_in_every_menu_bar() {
    for (label, source) in [
        ("main.slint", include_str!("../../ui/main.slint")),
        (
            "dock/region.slint",
            include_str!("../../ui/dock/region.slint"),
        ),
    ] {
        // Copy and Paste exist only while the Graph canvas is the active edit
        // context (there is no node-tree copy/paste), each guarded by the same
        // presence condition.
        assert!(
            item_has_presence_condition(source, "Copy", "EditorBridge.graph-edit-context-active"),
            "{label}: Graph Copy must appear only in the Graph edit context"
        );
        assert!(
            item_has_presence_condition(source, "Paste", "EditorBridge.graph-edit-context-active"),
            "{label}: Graph Paste must appear only in the Graph edit context"
        );

        // Each clipboard callback fires from exactly one call site.
        assert_eq!(
            source.matches("EditorBridge.graph-copy()").count(),
            1,
            "{label}: Copy must route through exactly one graph-copy call site"
        );
        assert_eq!(
            source.matches("EditorBridge.graph-paste(").count(),
            1,
            "{label}: Paste must route through exactly one graph-paste call site"
        );
        assert_eq!(
            source.matches("EditorBridge.graph-duplicate()").count(),
            1,
            "{label}: Duplicate must route through exactly one graph-duplicate call site"
        );

        // Paste enablement reflects the mirrored clipboard state.
        let paste_pos = source
            .find("title: \"Paste\";")
            .unwrap_or_else(|| panic!("{label}: Graph Paste MenuItem not found"));
        assert!(
            source[paste_pos..].contains("enabled: EditorBridge.graph-clipboard-has-fragment"),
            "{label}: Graph Paste must enable on stored clipboard state"
        );

        // The shared Duplicate routes to the graph callback in the Graph edit
        // context and keeps its exact node behavior otherwise.
        let dup_pos = source
            .find("title: \"Duplicate\";")
            .unwrap_or_else(|| panic!("{label}: Duplicate MenuItem not found"));
        let delete_pos = source[dup_pos..]
            .find("title: \"Delete\";")
            .map(|offset| dup_pos + offset)
            .unwrap_or_else(|| panic!("{label}: Delete must follow Duplicate"));
        let dup_body = &source[dup_pos..delete_pos];
        assert!(
            dup_body.contains("if (EditorBridge.graph-edit-context-active) {")
                && dup_body.contains("EditorBridge.graph-duplicate();")
                && dup_body.contains("EditorBridge.duplicate-node();"),
            "{label}: Duplicate must branch to graph-duplicate in the Graph context \
             and keep duplicate-node otherwise"
        );
    }
}

/// Commit 15: clipboard availability is service-owned (shared across windows), so
/// it is mirrored main->floating; the companion active-edit-context signal is
/// per-window focus and must NOT be mirrored (mirroring would clobber a floated
/// window's own canvas focus).
#[test]
fn graph_clipboard_flag_is_mirrored_but_edit_context_is_not() {
    let sync = include_str!("surface_sync.rs");
    assert!(
        sync.contains(
            "set_graph_clipboard_has_fragment(source.get_graph_clipboard_has_fragment())"
        ),
        "clipboard availability must be mirrored to floating windows"
    );
    assert!(
        !sync.contains("set_graph_edit_context_active("),
        "graph-edit-context-active is per-window focus and must not be mirrored"
    );
}

/// Commit 16 INVARIANT: the minimap navigation gesture obeys the same capture
/// invariant as the background pan. A press or drag re-centers the viewport by
/// writing the LOCAL pan props only; committing (reprojecting) mid-gesture would
/// rebuild the row model and drop the TouchArea's pointer capture. The single
/// persist happens on release, through the shared commit-viewport path.
#[test]
fn graph_minimap_navigation_commits_viewport_only_on_release() {
    let panel = include_str!("../../ui/panels/graph.slint");

    // Bound the scan to the minimap overlay block.
    let start = panel
        .find("// Minimap overlay:")
        .expect("the minimap must document its overlay block");
    let end = panel[start..]
        .find("if !EditorBridge.graph-has-document: PanelEmptyState")
        .map(|offset| start + offset)
        .expect("the empty-state must follow the minimap block");
    let minimap = &panel[start..end];

    // The overlay is gated on the (mirrored) visibility flag.
    assert!(
        minimap.contains("if EditorBridge.graph-minimap-visible: minimap := Rectangle"),
        "the minimap must be gated on graph-minimap-visible"
    );
    // The fit is data-driven from the pushed content bounds (mirroring the pure
    // minimap_fit_region / minimap_transform helpers), not a Rust-pushed transform.
    assert!(
        minimap.contains("EditorBridge.graph-content-width") && minimap.contains("fit-scale"),
        "the minimap fit must be computed reactively from the content bounds"
    );

    // Press region: from the press marker to the release marker. Re-centers the
    // viewport locally; it must not commit.
    let press_start = minimap
        .find("// Minimap press:")
        .expect("the minimap must document its press handler");
    let release_marker = minimap
        .find("// Minimap release:")
        .expect("the minimap must document its release branch");
    let press = &minimap[press_start..release_marker];
    assert!(
        press.contains("EditorBridge.graph-pan-x =")
            && press.contains("EditorBridge.graph-pan-y ="),
        "the minimap press must update the local pan props"
    );
    assert!(
        !press.contains("commit-viewport"),
        "the minimap press must not commit (it would drop pointer capture mid-gesture)"
    );

    // Release region: from the release marker to the moved handler. The sole
    // commit site.
    let moved_marker = minimap
        .find("moved =>")
        .map(|offset| offset)
        .expect("the minimap must have a moved handler");
    let release = &minimap[release_marker..moved_marker];
    assert!(
        release.contains("root.commit-viewport()"),
        "the minimap release must persist the panned viewport through commit-viewport"
    );

    // Drag region: from the drag marker to the end of the block. Re-centers
    // locally on every move; it must not commit.
    let drag_start = minimap
        .find("// Minimap drag:")
        .expect("the minimap must document its drag handler");
    let drag = &minimap[drag_start..];
    assert!(
        drag.contains("EditorBridge.graph-pan-x =") && drag.contains("EditorBridge.graph-pan-y ="),
        "the minimap drag must update the local pan props on every move"
    );
    assert!(
        !drag.contains("commit-viewport"),
        "the minimap drag must stay local (no commit until release)"
    );

    // The minimap block commits the viewport exactly once: on release.
    assert_eq!(
        minimap.matches("root.commit-viewport()").count(),
        1,
        "the minimap must commit exactly once, on release"
    );
}

/// Commit 16: the minimap's content bounds are pushed on every graph sync from
/// the existing graph_bounds helper (shifted into surface space by the projection
/// origin), and -- like the node rows and the visibility toggle -- mirrored to
/// floating windows so a floated minimap frames the same region.
#[test]
fn graph_minimap_content_bounds_pushed_on_sync_and_mirrored() {
    let surface = include_str!("graph_surface.rs");
    assert!(
        surface.contains("graph_bounds("),
        "the content bounds must be derived from the existing graph_bounds helper"
    );
    for setter in [
        "set_graph_content_x",
        "set_graph_content_y",
        "set_graph_content_width",
        "set_graph_content_height",
    ] {
        assert!(
            surface.contains(setter),
            "graph_surface.rs must push {setter} on the graph sync"
        );
    }

    let sync = include_str!("surface_sync.rs");
    for setter in [
        "set_graph_content_x(source.get_graph_content_x())",
        "set_graph_content_y(source.get_graph_content_y())",
        "set_graph_content_width(source.get_graph_content_width())",
        "set_graph_content_height(source.get_graph_content_height())",
        "set_graph_minimap_visible(source.get_graph_minimap_visible())",
    ] {
        assert!(
            sync.contains(setter),
            "surface_sync.rs must mirror {setter} to floating windows"
        );
    }
}

/// Commit 16: the toolbar toggle drives the mirrored visibility flag and is drawn
/// with a genuine vendored Heroicon (20/solid `map`).
#[test]
fn graph_minimap_toggle_uses_map_heroicon() {
    let panel = include_str!("../../ui/panels/graph.slint");
    assert!(
        panel.contains("icon: Icons.map;"),
        "the minimap toggle must use the map icon"
    );
    assert!(
        panel.contains("active: EditorBridge.graph-minimap-visible;"),
        "the toggle's active fill must reflect graph-minimap-visible"
    );
    assert!(
        panel.contains("EditorBridge.graph-minimap-visible = !EditorBridge.graph-minimap-visible;"),
        "the toggle must flip graph-minimap-visible"
    );

    // The map token resolves to a genuine vendored Heroicon asset (the same map
    // glyph the tilemap asset-kind token uses).
    let icons = include_str!("../../ui/icons.slint");
    assert!(
        icons.contains("out property <image> map: @image-url(\"icons-png/map.png\")"),
        "icons.slint must register a genuine vendored map Heroicon"
    );
}

/// INVARIANT (finding E26): a floating window's TouchArea naturally reports
/// points relative to ITS OWN window, but MAIN's drop-zone hit-test expects
/// MAIN-window-relative coordinates. The panel-drag-moved/dropped forwarders
/// must translate through the two windows' screen positions rather than
/// passing the raw floating-relative point straight through (unlike every
/// other forwarded callback, which is a plain passthrough).
#[test]
fn floating_panel_drag_coordinates_are_translated_before_forwarding() {
    let forwarder_src = include_str!("floating_forwarders.rs");

    assert!(
        forwarder_src.contains("fn floating_point_to_main_window("),
        "floating_forwarders.rs must define a floating-to-main coordinate translator"
    );
    let translator_start = forwarder_src
        .find("fn floating_point_to_main_window(")
        .unwrap();
    let translator_body = &forwarder_src[translator_start..];
    assert!(
        translator_body.contains("floating.window().position()")
            && translator_body.contains("main.window().position()"),
        "the translator must diff the two windows' OS screen positions"
    );

    // Unlike the generic forward2! passthrough used for every other panel
    // action, the drag callbacks must route through the translator.
    assert!(
        forwarder_src.contains("bridge.on_panel_drag_moved(move |x, y| {")
            && forwarder_src.contains("bridge.on_panel_drag_dropped(move |x, y| {"),
        "panel-drag-moved/dropped must be hand-wired (not the generic forward2! macro) so \
         they can translate coordinates"
    );
    assert!(
        !forwarder_src.contains("forward2!(on_panel_drag_moved, invoke_panel_drag_moved, x, y)"),
        "panel-drag-moved must no longer use the raw-passthrough forward2! macro"
    );
    assert!(
        !forwarder_src
            .contains("forward2!(on_panel_drag_dropped, invoke_panel_drag_dropped, x, y)"),
        "panel-drag-dropped must no longer use the raw-passthrough forward2! macro"
    );

    // The drag-armed flag/panel-id must also be mirrored onto the floating
    // window's OWN bridge (a separate global instance from MAIN's), since the
    // floating tab's `moved` handler re-checks them on every subsequent move.
    let started_start = forwarder_src.find("bridge.on_panel_drag_started(move |panel| {").expect(
        "on_panel_drag_started must be hand-wired too, to mirror drag state onto the floating bridge",
    );
    let started_end = forwarder_src[started_start..]
        .find("\n    {\n        let weak_main")
        .map(|n| started_start + n)
        .unwrap_or(forwarder_src.len());
    let started_body = &forwarder_src[started_start..started_end];
    assert!(
        started_body.contains("floating_bridge.set_panel_drag_active(true)")
            && started_body.contains("floating_bridge.set_panel_drag_panel_id(panel.clone())"),
        "on_panel_drag_started must mirror panel-drag-active/panel-drag-panel-id onto the \
         floating window's own bridge"
    );
}

/// INVARIANT (finding E19, upgraded by N3): every panel-tab drag legitimately
/// claims the shared tooltip bubble (it is the tab's own "Drag to dock <Panel>"
/// tooltip). If the drag ends by floating the tab, that leaf/bubble instance is
/// torn down mid-claim and its `changed shown` hide transition never fires, so
/// the claim -- and the chip it painted -- would otherwise persist forever
/// wherever the pointer last was (including over the live Game View during
/// Play). `clear_panel_drag` runs at the end of every drag (dock, float, or
/// cancel) on MAIN and every floating window, so clearing the tooltip claim
/// there is the one fix point that covers all of them.
#[test]
fn clear_panel_drag_clears_stale_tooltip_claim() {
    let surface_sync_src = include_str!("surface_sync.rs");
    let start = surface_sync_src
        .find("pub(super) fn clear_panel_drag(")
        .expect("clear_panel_drag must exist");
    let end = surface_sync_src[start..]
        .find("\npub(super) fn ")
        .map(|n| start + n)
        .unwrap_or(surface_sync_src.len());
    let body = &surface_sync_src[start..end];

    assert!(
        body.contains("let reset_tooltip = |tooltips: &Tooltips<'_>| {"),
        "clear_panel_drag must clear the tooltip state through one closure applied to every window"
    );
    for setter in [
        "set_tooltip_text(SharedString::new())",
        "set_tooltip_x(0.0)",
        "set_tooltip_y(0.0)",
    ] {
        assert!(
            body.contains(setter),
            "clear_panel_drag's reset closure must clear the stale tooltip claim: `{setter}`"
        );
    }
    // Clearing the text alone loses a race with the dying bubble's 150ms
    // refresh timer: the tab still holds the current claim and its `shown`
    // never flips, so the timer re-publishes the text right after the reset
    // and THEN the tab dies (observed live floating the solo Inspector tab).
    // Invalidating the claim stops that timer -- its `running` condition
    // requires holding the current claim -- so the re-publish never fires.
    assert!(
        body.contains("set_tooltip_claim(tooltips.get_tooltip_claim() + 1)"),
        "clear_panel_drag must invalidate the tooltip claim, not just clear the text"
    );
    assert!(
        body.contains("for_each_floating_window"),
        "the tooltip clear must run on every floating window too, not just MAIN"
    );
}

/// INVARIANT (finding E19's cancel path): a compositor-cancelled grab
/// (PointerEventKind.cancel -- a popup or system gesture steals the pointer
/// mid-drag) never delivers a drop, so it needs its own route into the one
/// shared `clear_panel_drag` reset. A bare local `panel-drag-active = false`
/// write in the cancel branch clears only THAT window's bridge instance: a
/// drag cancelled in a floating window would leave MAIN's overlay painted and
/// every main-window tab tooltip suppressed, and the next surface sync would
/// re-poison the floating bridge from MAIN's stale value.
#[test]
fn cancelled_panel_drags_funnel_through_clear_panel_drag() {
    let bridge_src = include_str!("../../ui/bridge.slint");
    let region_src = include_str!("../../ui/dock/region.slint");
    let drag_src = include_str!("dock_actions/drag.rs");
    let forwarder_src = include_str!("floating_forwarders.rs");

    assert!(
        bridge_src.contains("callback panel-drag-cancelled();"),
        "bridge.slint must declare the cancel funnel alongside started/moved/dropped"
    );
    assert!(
        !region_src.contains("EditorBridge.panel-drag-active = false"),
        "no cancel branch may write panel-drag-active on its LOCAL bridge; it must \
         invoke panel-drag-cancelled() so the Rust reset clears every surface"
    );
    assert_eq!(
        region_src
            .matches("EditorBridge.panel-drag-cancelled();")
            .count(),
        2,
        "both drag sources (DockLeaf's tab and the floating drag-back tab) must \
         funnel their cancel branch through panel-drag-cancelled()"
    );

    let start = drag_src
        .find("bridge.on_panel_drag_cancelled({")
        .expect("drag.rs must wire the cancel funnel");
    let end = drag_src[start + 1..]
        .find("bridge.on_")
        .map(|n| start + 1 + n)
        .unwrap_or(drag_src.len());
    assert!(
        drag_src[start..end].contains("clear_panel_drag(&window)"),
        "the cancel handler must route into the same clear_panel_drag reset the \
         dropped path uses"
    );

    assert!(
        forwarder_src.contains("forward0!(on_panel_drag_cancelled, invoke_panel_drag_cancelled);"),
        "floating windows must forward the cancel to MAIN (no coordinates, so the \
         generic macro is correct here)"
    );
}

/// INVARIANT (finding E24): a panel body that switches between an empty state
/// and non-empty content via `if` cannot get its size from a VerticalLayout --
/// BOTH
/// layout shapes fail. A conditional (`if`) direct layout child never receives
/// its stretch height (Slint solves the layout without the conditional's
/// subtree), and hosting the conditionals inside a layout-sized stretchy
/// Rectangle collapses their `height: 100%` to 0px, because parent-relative
/// height bindings against a layout-managed element resolve before the layout
/// is sized (region.slint's PanelBody note; found live TWICE: first the Tasks
/// list below the panel's bottom edge, then -- with the stretchy-host shape --
/// a 0-tall empty state centered in the overflowing host with the footer
/// pushed offscreen). The body must instead be an UNCONDITIONAL host with
/// CONCRETE geometry bindings off root (asset_preview.slint's preview-cell
/// pattern), inside which each variant's `width/height: 100%` resolves against
/// real bindings. The whole suite was green with both broken layouts, so only
/// this structural pin keeps a future "simplification" from reverting it.
#[test]
fn conditional_panel_bodies_keep_an_unconditional_stretchy_host() {
    // Strip line comments and collapse all whitespace so the assertion pins
    // structure, not formatting.
    fn normalized(src: &str) -> String {
        src.lines()
            .map(|line| line.split("//").next().unwrap_or(line))
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    for (name, src, non_empty_body, empty_message, body_height) in [
        (
            "panels/tasks.slint",
            include_str!("../../ui/panels/tasks.slint"),
            "tasks-list := ListView",
            "No queued tasks",
            // Tasks only reserves the bottom strip while jobs exist.
            "Math.max(0px, root.height - Theme.row-height - (root.rows.length > 0 ? Theme.toolbar-height : 0px))",
        ),
        (
            "panels/debugger.slint",
            include_str!("../../ui/panels/debugger.slint"),
            "Rectangle",
            "No runtime diagnostics",
            "Math.max(0px, root.height - Theme.row-height)",
        ),
    ] {
        let flat = normalized(src);
        let host = format!(
            "body := Rectangle {{ \
             x: 0; y: Theme.row-height; width: root.width; \
             height: {body_height}; \
             if root.rows.length == 0: PanelEmptyState {{ \
             width: 100%; height: 100%; message: \"{empty_message}\"; }} \
             if root.rows.length > 0: {non_empty_body} {{ \
             width: 100%; height: 100%;"
        );
        assert!(
            flat.contains(&host),
            "{name}: the empty-state/content conditionals must sit inside an \
             unconditional body host with concrete geometry off root \
             (finding E24); expected structure:\n{host}"
        );
        // Both broken shapes relied on layout stretch to size the body; any
        // vertical-stretch in these panels means the solver is back in charge
        // of the body height.
        assert!(
            !flat.contains("vertical-stretch"),
            "{name}: the panel body must be sized by concrete bindings, not \
             layout stretch (finding E24) -- a conditional direct layout child \
             never receives stretch height, and a layout-sized host collapses \
             its children's `height: 100%` to 0px"
        );
    }

    let debugger_flat = normalized(include_str!("../../ui/panels/debugger.slint"));
    assert!(
        debugger_flat.contains(
            "debugger-list := ListView { y: Theme.row-height; width: 100%; \
             height: Math.max(0px, parent.height - Theme.row-height);"
        ),
        "panels/debugger.slint: the non-empty body wrapper must size its diagnostics \
         list from the concrete wrapper height"
    );

    // The Tasks footer only stays visible because it is pinned to the bottom
    // edge with the same concrete math; a layout would push it offscreen the
    // moment the body overflows.
    let tasks_flat = normalized(include_str!("../../ui/panels/tasks.slint"));
    assert!(
        tasks_flat.contains("visible: root.rows.length > 0; x: 0; y: root.height - Theme.toolbar-height; width: root.width; height: Theme.toolbar-height;"),
        "panels/tasks.slint: the Clear-finished footer must be pinned to the \
         bottom edge with concrete bindings and hidden when no tasks exist (finding E24)"
    );
}

#[test]
fn play_controls_are_not_render_package_gated_in_every_surface() {
    for (label, source) in [
        ("main.slint", include_str!("../../ui/main.slint")),
        (
            "dock/region.slint",
            include_str!("../../ui/dock/region.slint"),
        ),
    ] {
        let play_pos = source
            .find("title: EditorBridge.is-playing ? \"Stop\" : \"Play\";")
            .unwrap_or_else(|| panic!("{label}: Play menu item not found"));
        let play_item = &source[play_pos..];
        let handler_end = play_item
            .find("MenuItem {\n                title: \"Pause\";")
            .unwrap_or_else(|| panic!("{label}: Play menu item block not bounded"));
        let play_item = &play_item[..handler_end];
        assert!(
            !play_item.contains("EditorBridge.can-use-render-view-mode"),
            "{label}: entering Play must not be gated on acacia-render; server/headless projects still run"
        );
    }

    let main = include_str!("../../ui/main.slint");
    let cluster_pos = main
        .find("cluster := HorizontalLayout")
        .expect("main.slint: transport cluster not found");
    let cluster = &main[cluster_pos..];
    let cluster_end = cluster
        .find("// Pause:")
        .expect("main.slint: transport cluster Play button block not bounded");
    let cluster_play = &cluster[..cluster_end];
    assert!(
        !cluster_play.contains("can-use-render-view-mode"),
        "main.slint: the toolbar transport Play button must not be gated on acacia-render"
    );
}

/// INVARIANT (finding X4): `absolute-position` is not reactive to ancestor
/// layout moves, so a one-shot `changed`-handler read goes stale the moment a
/// dock reflow, panel resize, or tab reorder shifts a held-open bubble out
/// from under the point already painted. `TooltipBubble` must self-heal via a
/// live-refresh Timer that re-publishes a FRESH `absolute-position` on an
/// interval, guarded so only the current claim holder can still be running.
#[test]
fn tooltip_bubble_self_heals_via_refresh_timer() {
    let tooltip_src = include_str!("../../ui/tooltip.slint");
    let start = tooltip_src
        .find("export component TooltipBubble")
        .expect("TooltipBubble must exist");
    let end = tooltip_src[start..]
        .find("\nexport component")
        .map(|n| start + n)
        .expect("TooltipBubble must be followed by another export");
    let bubble = &tooltip_src[start..end];

    let timer_start = bubble
        .find("Timer {")
        .expect("TooltipBubble must host a refresh Timer");
    let timer = &bubble[timer_start..];
    assert!(
        timer.contains(
            "running: root.shown && root.text != \"\" && Tooltips.tooltip-claim == root.my-claim"
        ),
        "the refresh timer must only run while THIS reporter still holds the live claim"
    );
    assert!(
        timer.contains("triggered =>") && timer.contains("root.publish()"),
        "the timer must republish a fresh absolute-position read on every tick"
    );

    // Both the `changed` handlers and the timer share one publish path, so a
    // fresh absolute-position read is never duplicated ad hoc.
    assert_eq!(
        bubble.matches("root.publish()").count(),
        3,
        "publish() must be called from changed-shown, changed-text, and the refresh timer"
    );
}

/// INVARIANT (finding N16): a tooltip bubble must carry a visible caret back to
/// the control that raised it, so a mispositioned/stale bubble (finding X4) is
/// at least traceable to its claimed anchor instead of floating free. The
/// caret's side must follow the same `tooltip-below` flag the reporter
/// publishes, and its x must be clamped into the bubble's own local bounds so
/// an edge-clamped bubble still gets a caret pointing back toward the anchor.
#[test]
fn tooltip_layer_draws_an_anchor_caret() {
    let tooltip_src = include_str!("../../ui/tooltip.slint");

    assert!(
        tooltip_src.contains("in-out property <length> tooltip-anchor-x;")
            && tooltip_src.contains("in-out property <bool> tooltip-below"),
        "the Tooltips global must carry the reporter's anchor center + side alongside tooltip-x/y"
    );

    let layer_start = tooltip_src
        .find("export component TooltipLayer")
        .expect("TooltipLayer must exist");
    let layer = &tooltip_src[layer_start..];
    assert!(
        layer.contains("commands: Tooltips.tooltip-below"),
        "the caret's path commands must switch on tooltip-below"
    );
    assert!(
        layer.contains("clamp(Tooltips.tooltip-anchor-x - root.x, 6px, root.width - 6px)"),
        "the caret must clamp into the bubble's own local bounds so it never draws outside it"
    );
}

/// INVARIANT (finding E19/X4 teardown class): a reporter destroyed while shown
/// never runs its `changed shown` hide, and it can even re-claim inside the
/// teardown dispatch after clear_panel_drag's reset -- found live when
/// floating the Inspector by its dock tab left "Drag to dock Inspector"
/// painted forever. Per-site `changed` guards cannot enumerate every teardown
/// path, so the always-alive TooltipLayer must clear the paint itself when the
/// publisher's heartbeat stops: every publish() bumps tooltip-heartbeat, and
/// the layer's watchdog clears text + invalidates the claim once a full tick
/// passes with no beat. The watchdog interval must fit at least two refresh
/// beats so a healthy publisher can never look dead.
#[test]
fn tooltip_layer_watchdog_clears_dead_publishers() {
    let tooltip_src = include_str!("../../ui/tooltip.slint");

    assert!(
        tooltip_src.contains("in-out property <int> tooltip-heartbeat;"),
        "the Tooltips global must carry the publisher liveness beacon"
    );

    let bubble_start = tooltip_src
        .find("export component TooltipBubble")
        .expect("TooltipBubble must exist");
    let bubble_end = tooltip_src[bubble_start..]
        .find("\nexport component")
        .map(|n| bubble_start + n)
        .expect("TooltipBubble must be followed by another export");
    let bubble = &tooltip_src[bubble_start..bubble_end];
    let publish_start = bubble
        .find("function publish()")
        .expect("TooltipBubble must define publish()");
    let publish_end = publish_start
        + bubble[publish_start..]
            .find("\n    }")
            .expect("publish() body must close");
    assert!(
        bubble[publish_start..publish_end].contains("Tooltips.tooltip-heartbeat += 1;"),
        "every publish (show, text change, AND each refresh-timer tick) must beat \
         the heartbeat -- the watchdog treats a silent publisher as dead"
    );

    let layer_start = tooltip_src
        .find("export component TooltipLayer")
        .expect("TooltipLayer must exist");
    let layer = &tooltip_src[layer_start..];
    assert!(
        layer.contains("root.last-heartbeat = Tooltips.tooltip-heartbeat;")
            && layer.contains("init => {"),
        "the layer must baseline the show-time beat at init, or the first tick \
         would clear a tooltip younger than one interval"
    );
    let watchdog_start = layer
        .find("watchdog := Timer {")
        .expect("TooltipLayer must host the watchdog Timer");
    let watchdog = &layer[watchdog_start..];
    assert!(
        watchdog.contains("if (Tooltips.tooltip-heartbeat == root.last-heartbeat)"),
        "the watchdog must compare against the recorded baseline, not clear unconditionally"
    );
    let clear_pos = watchdog
        .find("Tooltips.tooltip-text = \"\";")
        .expect("the watchdog must clear the orphaned paint");
    let bump_pos = watchdog
        .find("Tooltips.tooltip-claim += 1;")
        .expect("the watchdog must invalidate the dead reporter's claim");
    let owner_clear_pos = watchdog
        .find("Tooltips.tooltip-owner = \"\";")
        .expect("the watchdog must clear the dead reporter's owner tag");
    assert!(
        bump_pos < owner_clear_pos && owner_clear_pos < clear_pos,
        "the claim bump must precede owner/text clearing so a stale my-claim \
         can never match and republish between the writes"
    );

    // 150ms refresh beats vs the watchdog tick: at least two beats must fit,
    // or scheduling jitter could starve a healthy publisher into looking dead.
    assert!(
        bubble.contains("interval: 150ms;") && watchdog.contains("interval: 450ms;"),
        "the watchdog interval must stay a comfortable multiple of the refresh \
         interval (update both together if either changes)"
    );
}

/// INVARIANT (finding X4): every scrolling row/tile view that hosts a
/// per-row/per-tile TooltipBubble
/// must clear the shared tooltip claim when its content set can change under a
/// live hover (scroll, recycle, or a row/tile being added or removed) -- a
/// delegate destroyed mid-hover never fires its own `changed shown` hide
/// transition, so the claim (and the bubble it painted) would otherwise stick.
///
/// A bare count of the `Tooltips.tooltip-text = "";` substring cannot
/// prove this: the exact same substring appears, unrelated, inside every
/// right-click context-menu handler in these panels (clearing the tooltip so
/// it does not linger over the native menu) -- deleting every real guard
/// still leaves those context-menu clears behind, satisfying a floor on the
/// substring alone. So this anchors on the guard's own handler instead
/// (`changed viewport-y => { ... }` for scroll motion, `changed item-count =>
/// { ... }` for asset-pane content changes, `changed
/// rows => { ... }` for wholesale model swaps under a stationary hover)
/// and only counts a clear that lands within a few lines of one of those
/// openers, mirroring how `list_views_have_a_wheel_scroll_workaround`
/// anchors on `scroll-event(event) => {` instead of a bare substring.
#[test]
fn per_row_tooltip_lists_clear_the_claim_on_content_change() {
    // Counts occurrences of `anchor` (a `changed <property> => {` handler
    // opener) whose body clears the shared tooltip claim within the next
    // `window_lines` lines. Bounded rather than requiring the clear on the
    // very next line so a guard body that does other bookkeeping first still
    // counts, while staying far short of reaching into an unrelated handler.
    fn guarded_content_change_count(src: &str, anchor: &str, window_lines: usize) -> usize {
        src.match_indices(anchor)
            .filter(|&(pos, _)| {
                let after = &src[pos + anchor.len()..];
                let window_end = after
                    .match_indices('\n')
                    .nth(window_lines)
                    .map(|(i, _)| i)
                    .unwrap_or(after.len());
                after[..window_end].contains("Tooltips.tooltip-text = \"\";")
            })
            .count()
    }

    for (name, src, guarded_lists) in [
        (
            "panels/hierarchy.slint",
            include_str!("../../ui/panels/hierarchy.slint"),
            4,
        ),
        (
            "panels/log.slint",
            include_str!("../../ui/panels/log.slint"),
            2,
        ),
        (
            "panels/tasks.slint",
            include_str!("../../ui/panels/tasks.slint"),
            2,
        ),
        (
            "panels/inspector.slint",
            include_str!("../../ui/panels/inspector.slint"),
            2,
        ),
        (
            "panels/assets.slint",
            include_str!("../../ui/panels/assets.slint"),
            4,
        ),
    ] {
        let guard_sites = [
            "changed viewport-y => {",
            "changed item-count => {",
            "changed rows => {",
        ]
        .iter()
        .map(|anchor| guarded_content_change_count(src, anchor, 10))
        .sum::<usize>();
        assert_eq!(
            guard_sites,
            guarded_lists,
            "{name}: expected exactly {guarded_lists} tooltip-claim scroll/content-change \
             guard(s) (a `changed viewport-y`/`changed item-count`/`changed rows` handler \
             that clears Tooltips.tooltip-text within {window_lines} lines), found \
             {guard_sites}",
            window_lines = 10,
        );
    }

    // The Tasks rows guard fires on a wholesale model swap (every jobs sync
    // builds a fresh ModelRc, tearing down all row delegates), where a hovered
    // Cancel button's dying bubble still holds the live claim: clearing the
    // text alone loses to its 150ms refresh timer (the E19 race), so this
    // guard must also invalidate the claim -- and it must stay gated on the
    // row bubble's own text so background job progress ticks cannot wipe an
    // unrelated tooltip elsewhere in the editor.
    let tasks_src = include_str!("../../ui/panels/tasks.slint");
    let rows_guard_pos = tasks_src
        .find("changed rows => {")
        .expect("tasks.slint must guard its rows-model swaps (finding X4's job-finish path)");
    let rows_guard = &tasks_src[rows_guard_pos..(rows_guard_pos + 400).min(tasks_src.len())];
    assert!(
        rows_guard.contains("Tooltips.tooltip-text == \"Cancel task\""),
        "the tasks rows guard must gate on the row bubble's own text"
    );
    assert!(
        rows_guard.contains("Tooltips.tooltip-claim += 1;"),
        "the tasks rows guard must invalidate the tooltip claim, not just clear the text"
    );

    // debugger.slint/profiler.slint host no per-row TooltipBubble
    // today (their rows are plain Text with no hover-claimed bubble), so they
    // need no guard; asserting that here catches a future per-row tooltip
    // being added to one of them without its matching guard.
    for name in ["debugger.slint", "profiler.slint"] {
        let src = match name {
            "debugger.slint" => include_str!("../../ui/panels/debugger.slint"),
            "profiler.slint" => include_str!("../../ui/panels/profiler.slint"),
            _ => unreachable!(),
        };
        assert!(
            !src.contains("TooltipBubble"),
            "{name} now hosts a TooltipBubble -- it needs a scroll/content-change tooltip-\
             claim guard (finding X4) alongside it, matching the other panels"
        );
    }
}

#[test]
fn log_row_tooltip_invalidation_is_owned_and_revokes_the_live_claim() {
    let tooltip_src = include_str!("../../ui/tooltip.slint");
    assert!(
        tooltip_src.contains("in-out property <string> tooltip-owner;")
            && tooltip_src.contains("in property <string> owner;")
            && tooltip_src.contains("Tooltips.tooltip-owner = root.owner;"),
        "TooltipBubble must publish a stable owner alongside its claim"
    );
    let bubble_start = tooltip_src
        .find("export component TooltipBubble")
        .expect("TooltipBubble must exist");
    let bubble_end = tooltip_src[bubble_start..]
        .find("\nexport component")
        .map(|offset| bubble_start + offset)
        .expect("TooltipBubble must be followed by another export");
    let bubble = &tooltip_src[bubble_start..bubble_end];
    assert_eq!(
        bubble.matches("Tooltips.tooltip-owner = \"\";").count(),
        1,
        "the current TooltipBubble claimant must clear its owner tag on hide"
    );

    let log_src = include_str!("../../ui/panels/log.slint");
    assert!(
        log_src.contains("owner: \"log-row\";"),
        "every log-row TooltipBubble must publish the log-row owner tag"
    );

    for anchor in ["changed rows => {", "changed viewport-y => {"] {
        let start = log_src
            .find(anchor)
            .unwrap_or_else(|| panic!("log panel is missing `{anchor}`"));
        let guard = &log_src[start..(start + 400).min(log_src.len())];
        let owner_check = guard
            .find("Tooltips.tooltip-owner == \"log-row\"")
            .unwrap_or_else(|| panic!("`{anchor}` must gate on log-row ownership"));
        let claim_bump = guard
            .find("Tooltips.tooltip-claim += 1;")
            .unwrap_or_else(|| panic!("`{anchor}` must revoke the live claim"));
        let owner_clear = guard
            .find("Tooltips.tooltip-owner = \"\";")
            .unwrap_or_else(|| panic!("`{anchor}` must clear stale ownership"));
        let text_clear = guard
            .find("Tooltips.tooltip-text = \"\";")
            .unwrap_or_else(|| panic!("`{anchor}` must clear the stale paint"));
        assert!(
            owner_check < claim_bump && claim_bump < owner_clear && owner_clear < text_clear,
            "`{anchor}` must check ownership, revoke the claim, then clear owner and text"
        );
    }
}

/// INVARIANT (dogfood finding X2): a freshly opened/activated text field must
/// not silently drop the first keystroke. `PopupWindow.show()` constructs a
/// brand-new content instance and re-runs its `init` handlers on every open
/// (confirmed in the vendored Slint 1.16 `ShowPopupWindow` codegen: `.show()`
/// calls `PopupId::new(...)` then `PopupId::user_init(...)`), so a search
/// field's `init => { self.focus(); }` reclaims focus from the parked root
/// scope (`EditorBridge.focus-window-root()`, run right before `.show()`) the
/// moment the popup opens. The Log command field is freshly instantiated
/// whenever the tab becomes active (region.slint's per-tab
/// `if panel-id == "log"`), so the same idiom applies there without a popup.
#[test]
fn first_focus_keystrokes_are_not_dropped() {
    let inspector_src = include_str!("../../ui/panels/inspector.slint");
    let log_src = include_str!("../../ui/panels/log.slint");

    let filter_field_positions: Vec<_> = inspector_src
        .match_indices("filter-field := FlatField {")
        .map(|(pos, _)| pos)
        .collect();
    assert_eq!(
        filter_field_positions.len(),
        2,
        "expected exactly 2 named popup search fields (reference picker + \
         component picker)"
    );
    for pos in filter_field_positions {
        // Both fields share a `commit-on-blur: false;` line right after their
        // `init` block; slice up to it and check the field seeds its own
        // focus there.
        let body_end = inspector_src[pos..]
            .find("commit-on-blur")
            .map(|rel| pos + rel)
            .unwrap_or(inspector_src.len());
        let body = &inspector_src[pos..body_end];
        assert!(
            body.contains("init => {") && body.contains("self.focus();"),
            "popup search field at byte {pos} must focus itself in `init`"
        );
    }

    let command_pos = log_src
        .find("placeholder: \"command (e.g. help, spawn-empty)\";")
        .expect("log command field not found");
    let command_end = log_src[command_pos..]
        .find("accepted(text)")
        .map(|rel| command_pos + rel)
        .expect("log command field's accepted handler not found");
    let command_body = &log_src[command_pos..command_end];
    assert!(
        command_body.contains("init => {") && command_body.contains("self.focus();"),
        "log command field must focus itself in `init` on each tab activation"
    );
}

/// INVARIANT (dogfood finding X3, corrected): the originally shipped fix
/// (per-row `scroll-event` handlers plus a `WheelScrollArea` wrapper, added
/// inside every `ListView`'s row template) could never fire. Slint 1.16's
/// `ListView` is built on `Flickable`, and `Flickable::handle_mouse_filter`'s
/// `MouseEvent::Wheel` arm intercepts a `TouchPhase::Started` event
/// unconditionally (confirmed in the vendored `i-slint-core`
/// `items/flickable.rs`) -- Flickable, an ancestor of every row, swallows the
/// event before any row's `TouchArea` ever sees it, discrete notch or not.
/// The real fix (`app::wheel_scroll`) is a window-level winit hook that
/// normalizes a `Started` notch into a synthetic `PointerScrolled` dispatch,
/// which needs none of the per-row plumbing. This asserts none of that inert
/// scaffolding remains anywhere it was added.
#[test]
fn list_views_have_no_inert_per_row_wheel_scaffolding() {
    let widgets_src = include_str!("../../ui/widgets.slint");
    let log_src = include_str!("../../ui/panels/log.slint");
    let hierarchy_src = include_str!("../../ui/panels/hierarchy.slint");
    let assets_src = include_str!("../../ui/panels/assets.slint");
    let debugger_src = include_str!("../../ui/panels/debugger.slint");
    let tasks_src = include_str!("../../ui/panels/tasks.slint");
    let profiler_src = include_str!("../../ui/panels/profiler.slint");
    let inspector_src = include_str!("../../ui/panels/inspector.slint");

    for (name, src) in [
        ("widgets.slint", widgets_src),
        ("panels/log.slint", log_src),
        ("panels/hierarchy.slint", hierarchy_src),
        ("panels/assets.slint", assets_src),
        ("panels/debugger.slint", debugger_src),
        ("panels/tasks.slint", tasks_src),
        ("panels/profiler.slint", profiler_src),
        ("panels/inspector.slint", inspector_src),
    ] {
        assert!(
            !src.contains("WheelScrollArea"),
            "{name}: the inert X3 WheelScrollArea workaround must be fully removed"
        );
        assert!(
            !src.contains("list-viewport-y") && !src.contains("target-viewport-y"),
            "{name}: the inert X3 forwarded-viewport plumbing must be fully removed"
        );
        assert!(
            !src.contains("scroll-event(event) => {"),
            "{name}: the inert X3 row scroll-event handler must be fully removed"
        );
    }

    // LayerMaskField's culling-mask popup (a ListView of shared MonoCheck
    // rows) was always a documented gap in the old sweep and needs no
    // wheel-scroll markup of its own now either -- the window-level hook
    // covers it automatically.
    assert_eq!(
        inspector_src
            .matches("component LayerMaskField inherits Rectangle {")
            .count(),
        1,
        "LayerMaskField must still exist unmodified"
    );

    // viewport.slint's own scroll-event (zoom, phase-agnostic by design and
    // unrelated to ListView scrolling) predates the X3 sweep and must stay
    // untouched by its reversal.
    let viewport_src = include_str!("../../ui/panels/viewport.slint");
    assert_eq!(
        viewport_src.matches("scroll-event(event) => {").count(),
        1,
        "viewport.slint's zoom scroll-event must be untouched"
    );
}

/// INVARIANT (dogfood finding X3, corrected): the window-level winit hook
/// (`app::wheel_scroll::install_wheel_scroll_hook`) must be installed on
/// every window that hosts a `ListView` -- the main editor window and every
/// floating panel window. (The launcher is a separate crate/binary with its
/// own single window and its own copy of the hook; covered by its own test.)
#[test]
fn wheel_scroll_hook_is_installed_on_every_editor_window() {
    let startup_src = include_str!("startup_context.rs");
    assert!(
        startup_src.contains("install_wheel_scroll_hook(window.window());"),
        "the main editor window must install the wheel-scroll hook at startup"
    );

    let dock_floating_src = include_str!("dock_floating.rs");
    assert!(
        dock_floating_src.contains("install_wheel_scroll_hook(floating.window());"),
        "every floating panel window must install the wheel-scroll hook"
    );
}

/// INVARIANT (log auto-scroll yank): the `changed row-count` auto-scroll
/// (finding E24) must only snap the log list to its newest entry while the
/// user is still pinned to the bottom -- otherwise a row streamed in during
/// Play mode yanks the view out from under anyone scrolled up to read a past
/// entry. `pinned-to-bottom` is maintained from `log-list`'s own `changed
/// viewport-y`, and a Slint element may only have a single `changed` block
/// per property, so that block must be the sole one on `viewport-y`.
#[test]
fn log_auto_scroll_only_snaps_while_pinned_to_bottom() {
    let log_src = include_str!("../../ui/panels/log.slint");

    assert!(
        log_src.contains("property <bool> pinned-to-bottom: true;"),
        "log.slint must track whether the view is pinned to the bottom, defaulting to true"
    );
    assert_eq!(
        log_src.matches("changed viewport-y => {").count(),
        1,
        "log-list may only have a single `changed viewport-y` block"
    );
    assert!(
        log_src.contains(
            "root.pinned-to-bottom = log-list.viewport-y\n                    <= (log-list.visible-height - log-list.viewport-height) + 4px;"
        ),
        "the changed viewport-y block must derive pinned-to-bottom from an at-or-below-the-\
         bottom-bound comparison (viewport-y is 0 at top and most negative at bottom)"
    );
    assert!(
        log_src.contains("if (root.pinned-to-bottom) {\n            log-list.viewport-y = min(0px, log-list.visible-height - log-list.viewport-height);\n        }"),
        "the row-count auto-scroll snap must be gated on pinned-to-bottom"
    );
}

// ---- Commit 3: projection-origin pan compensation ----
//
// The projection origin is `GRAPH_MARGIN - graph_bounds.min`, so any bounds-changing
// edit shifts the origin and therefore every element rect. `reconcile_graph_origin_shift`
// slides the session pan by the opposite amount and persists it through the session
// viewport so the on-screen view never jumps after the commit lands. These tests drive
// the reconcile against a live service (no `MainWindow` harness exists in this crate)
// and read the projection + service view state directly.

/// Build a live service with an open two-node graph at known positions and return the
/// node ids. `anchor` sits at `anchor_pos` (the bounds-defining top-left corner);
/// moving it further left/up forces a projection-origin shift. `filename` keys the
/// asset path so two fixtures used in one test carry distinct (v4-random) asset ids.
fn open_graph_pan_fixture(
    filename: &str,
    anchor_pos: [f32; 2],
    other_pos: [f32; 2],
) -> (
    EditorService,
    tempfile::TempDir,
    acacia_graph::NodeId,
    acacia_graph::NodeId,
) {
    use acacia_graph::{
        descriptor, GraphDocument, GraphId, GraphNode, GraphSourceDocument, NodeId,
    };

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut service, _project) = EditorService::create_project(&project_dir, None).unwrap();
    let rel = format!("assets/graphs/{filename}.acaciadata");
    let source_file = project_dir.join(&rel);
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let anchor = NodeId::new();
    let other = NodeId::new();
    let node = |id, position| GraphNode {
        id,
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: 1,
        position,
        authored_size: Some([200.0, 120.0]),
        parent: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    let mut document =
        GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    document.nodes.push(node(anchor, anchor_pos));
    document.nodes.push(node(other, other_pos));
    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source_file, canonical.source_bytes()).unwrap();

    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == rel)
        .expect("the graph source must register as an asset")
        .id
        .clone();
    service.select_asset(&asset_id);
    assert!(
        service.graph_snapshot().is_some(),
        "selecting the graph asset must open a session"
    );
    (service, temp, anchor, other)
}

/// The projection origin the current snapshot would use (matches the value the real
/// sync feeds `reconcile_graph_origin_shift`).
fn graph_projection_origin(service: &EditorService) -> [f32; 2] {
    let snapshot = service.graph_snapshot().unwrap();
    super::graph_surface::project_graph_snapshot(&snapshot)
        .unwrap()
        .origin
}

/// The surface-space rect of `node` in the current projection.
fn graph_node_rect(service: &EditorService, node: acacia_graph::NodeId) -> (f32, f32) {
    let snapshot = service.graph_snapshot().unwrap();
    let projection = super::graph_surface::project_graph_snapshot(&snapshot).unwrap();
    let rect = projection
        .nodes
        .into_iter()
        .find(|projected| projected.id == node)
        .expect("the reference node must project")
        .rect;
    (rect.x, rect.y)
}

/// Moving the bounds-defining node shifts the origin, and the compensation both keeps
/// the reference (non-moved) node fixed on screen and slides the session pan by exactly
/// `-Δorigin * zoom`.
#[test]
fn graph_origin_shift_compensation_keeps_reference_node_fixed_and_shifts_pan() {
    use std::collections::BTreeMap;

    let (mut service, _temp, anchor, reference) =
        open_graph_pan_fixture("shift", [100.0, 100.0], [400.0, 300.0]);
    let zoom = 1.5_f32;
    service.set_graph_viewport([64.0, -48.0], zoom);

    // Baseline sync: seed the stored origin for this document; the first sync of a
    // document never compensates.
    let origin_before = graph_projection_origin(&service);
    let snapshot_before = service.graph_snapshot().unwrap();
    let pan_seed = super::graph_surface::reconcile_graph_origin_shift(
        &mut service,
        &snapshot_before,
        origin_before,
    );
    assert_eq!(
        pan_seed,
        [64.0, -48.0],
        "the first sync must not compensate"
    );

    // The reference node's on-screen position under the seeded view.
    let (ref_x0, ref_y0) = graph_node_rect(&service, reference);
    let screen0 = [pan_seed[0] + ref_x0 * zoom, pan_seed[1] + ref_y0 * zoom];

    // Move the bounds-defining node further left/up: bounds.min shrinks, so the origin
    // (GRAPH_MARGIN - bounds.min) grows.
    let mut positions = BTreeMap::new();
    positions.insert(anchor, [40.0, 30.0]);
    let (result, _) = service.move_graph_nodes("Move anchor node", positions);
    assert_eq!(
        result.status,
        acacia_editor::service::EditorCommandStatus::Succeeded
    );

    let origin_after = graph_projection_origin(&service);
    let delta = [
        origin_after[0] - origin_before[0],
        origin_after[1] - origin_before[1],
    ];
    assert!(
        delta[0] > 0.0 && delta[1] > 0.0,
        "moving the bounds-defining node left/up must grow the origin (delta {delta:?})"
    );

    let snapshot_after = service.graph_snapshot().unwrap();
    let pan_after = super::graph_surface::reconcile_graph_origin_shift(
        &mut service,
        &snapshot_after,
        origin_after,
    );

    // (b) the session pan shifted by exactly -Δorigin * zoom ...
    assert!((pan_after[0] - (pan_seed[0] - delta[0] * zoom)).abs() < 1e-3);
    assert!((pan_after[1] - (pan_seed[1] - delta[1] * zoom)).abs() < 1e-3);
    // ... and it was persisted into the session, not merely returned to the caller.
    let persisted = service.graph_snapshot().unwrap().view.pan;
    assert!((persisted[0] - pan_after[0]).abs() < 1e-3);
    assert!((persisted[1] - pan_after[1]).abs() < 1e-3);

    // (a) the reference node's on-screen position is unchanged within f32 epsilon.
    let (ref_x1, ref_y1) = graph_node_rect(&service, reference);
    let screen1 = [pan_after[0] + ref_x1 * zoom, pan_after[1] + ref_y1 * zoom];
    assert!(
        (screen1[0] - screen0[0]).abs() < 1e-3,
        "reference node jumped horizontally: {screen0:?} -> {screen1:?}"
    );
    assert!(
        (screen1[1] - screen0[1]).abs() < 1e-3,
        "reference node jumped vertically: {screen0:?} -> {screen1:?}"
    );
}

/// A second sync with no model change sees a zero origin delta and must not move the
/// pan again -- the compensation is applied once, on the sync that observes the shift.
#[test]
fn graph_origin_shift_compensation_is_idempotent_without_a_model_change() {
    use std::collections::BTreeMap;

    let (mut service, _temp, anchor, _reference) =
        open_graph_pan_fixture("idem", [100.0, 100.0], [400.0, 300.0]);
    service.set_graph_viewport([10.0, 20.0], 1.0);

    // Seed the origin.
    let origin0 = graph_projection_origin(&service);
    let snapshot0 = service.graph_snapshot().unwrap();
    super::graph_surface::reconcile_graph_origin_shift(&mut service, &snapshot0, origin0);

    // Shift the origin and let the first post-edit sync compensate.
    let mut positions = BTreeMap::new();
    positions.insert(anchor, [20.0, 10.0]);
    service.move_graph_nodes("Move anchor node", positions);
    let origin1 = graph_projection_origin(&service);
    let snapshot1 = service.graph_snapshot().unwrap();
    let pan1 =
        super::graph_surface::reconcile_graph_origin_shift(&mut service, &snapshot1, origin1);

    // A subsequent sync with no model change: same origin, so no further compensation.
    let origin2 = graph_projection_origin(&service);
    assert_eq!(
        origin2, origin1,
        "an unchanged model must not shift the origin"
    );
    let snapshot2 = service.graph_snapshot().unwrap();
    let pan2 =
        super::graph_surface::reconcile_graph_origin_shift(&mut service, &snapshot2, origin2);
    assert!(
        (pan2[0] - pan1[0]).abs() < 1e-4 && (pan2[1] - pan1[1]).abs() < 1e-4,
        "an unchanged sync must leave the pan fixed ({pan1:?} then {pan2:?})"
    );
}

/// Switching to a different document must never compensate the new document's pan
/// against the previous document's origin: the guard keys the stored origin by asset
/// id, so a switch re-seeds without a bogus delta.
#[test]
fn graph_origin_shift_compensation_does_not_leak_across_a_document_switch() {
    let (mut service_a, _temp_a, _anchor_a, _ref_a) =
        open_graph_pan_fixture("doc-a", [100.0, 100.0], [400.0, 300.0]);
    // Document B's bounds min is far from A's, so the two documents' origins differ.
    let (mut service_b, _temp_b, _anchor_b, _ref_b) =
        open_graph_pan_fixture("doc-b", [900.0, 800.0], [1200.0, 1000.0]);

    service_a.set_graph_viewport([5.0, 5.0], 1.0);
    let origin_a = graph_projection_origin(&service_a);
    let snapshot_a = service_a.graph_snapshot().unwrap();
    super::graph_surface::reconcile_graph_origin_shift(&mut service_a, &snapshot_a, origin_a);

    // Now sync document B. Its asset id differs from A's, so the reconcile must take the
    // re-seed branch and leave B's pan exactly as it went in.
    service_b.set_graph_viewport([70.0, -30.0], 1.0);
    let origin_b = graph_projection_origin(&service_b);
    let snapshot_b = service_b.graph_snapshot().unwrap();
    assert_ne!(
        snapshot_a.asset_id, snapshot_b.asset_id,
        "the two documents must have distinct asset ids"
    );
    assert_ne!(
        origin_a, origin_b,
        "the two documents must have distinct origins for a meaningful guard"
    );
    let pan_b =
        super::graph_surface::reconcile_graph_origin_shift(&mut service_b, &snapshot_b, origin_b);
    assert_eq!(
        pan_b,
        [70.0, -30.0],
        "a document switch must not compensate the new document's pan"
    );
    assert_eq!(
        service_b.graph_snapshot().unwrap().view.pan,
        [70.0, -30.0],
        "the switched-to document's session pan must be untouched"
    );
}

/// PARITY: the graph panel's native node-body layout constants (the
/// `GraphMetrics` global in ui/panels/graph.slint) must equal the Rust
/// projection's `NODE_HEADER_HEIGHT` / `PROPERTY_ROW_HEIGHT` in
/// graph_projection.rs. The native header strip and the property rows lay out
/// against exactly the surface geometry the projection reserves for them (the
/// row y-coordinates already assume those pixel heights), so any drift between
/// the two sides would misalign every native node body under the
/// render-disabled fallback. Both sides are scanned from source and compared,
/// so bumping one constant without the other trips here.
#[test]
fn graph_layout_constants_mirror_the_rust_projection_consts() {
    let rust_src = include_str!("../graph_projection.rs");
    let slint_src = include_str!("../../ui/panels/graph.slint");

    // `const NAME: f32 = <n>;` -> <n>.
    fn rust_const_px(src: &str, name: &str) -> f32 {
        let marker = format!("const {name}: f32 = ");
        let start = src
            .find(&marker)
            .unwrap_or_else(|| panic!("graph_projection.rs is missing `{marker}`"))
            + marker.len();
        let rest = &src[start..];
        let end = rest
            .find(';')
            .unwrap_or_else(|| panic!("`{name}` const is not terminated"));
        rest[..end]
            .trim()
            .parse::<f32>()
            .unwrap_or_else(|_| panic!("`{name}` is not a plain f32 literal"))
    }

    // `<name>: <n>px;` in the GraphMetrics global -> <n>. The `<name>: ` colon
    // form only appears on the definition; every consumer reads it as
    // `GraphMetrics.<name> * ...` with no trailing colon, so the first hit is
    // the global's value.
    fn slint_metric_px(src: &str, name: &str) -> f32 {
        let marker = format!("{name}: ");
        let start = src
            .find(&marker)
            .unwrap_or_else(|| panic!("graph.slint GraphMetrics is missing `{marker}`"))
            + marker.len();
        let rest = &src[start..];
        let end = rest
            .find("px;")
            .unwrap_or_else(|| panic!("`{name}` metric is not a plain `<n>px;` length"));
        rest[..end]
            .trim()
            .parse::<f32>()
            .unwrap_or_else(|_| panic!("`{name}` metric is not a plain px literal"))
    }

    assert_eq!(
        slint_metric_px(slint_src, "node-header-height"),
        rust_const_px(rust_src, "NODE_HEADER_HEIGHT"),
        "GraphMetrics.node-header-height must mirror NODE_HEADER_HEIGHT"
    );
    assert_eq!(
        slint_metric_px(slint_src, "property-row-height"),
        rust_const_px(rust_src, "PROPERTY_ROW_HEIGHT"),
        "GraphMetrics.property-row-height must mirror PROPERTY_ROW_HEIGHT"
    );
}

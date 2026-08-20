use super::*;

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
    write_package_test_project(temp.path(), &["acacia-rendering2d"]);
    assert_eq!(
        render_authoring_capabilities_for_project(temp.path()).unwrap(),
        (true, true, false)
    );

    write_package_test_project(temp.path(), &["acacia-rendering3d"]);
    assert_eq!(
        render_authoring_capabilities_for_project(temp.path()).unwrap(),
        (true, false, true)
    );

    write_package_test_project(temp.path(), &["acacia-rendering"]);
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

pub(super) fn item_has_presence_condition(source: &str, title: &str, condition: &str) -> bool {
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
    for source in [super::main_ui_source(), super::dock_region_ui_source()] {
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
        ("main.slint", super::main_ui_source()),
        ("dock/region.slint", super::dock_region_ui_source()),
        ("panels/hierarchy.slint", super::hierarchy_ui_source()),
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
    let inspector = super::inspector_ui_source()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let attachable_gate = "InspectorContract.component-options.length > 0 \
         || InspectorContract.component-picker-needs-build";
    // The gate's two halves are the Inspector's own state: they must be read
    // off the panel's contract global, not off the shell-wide EditorBridge that
    // every other panel also binds to.
    let bridge_src = super::bridge_ui_source();
    for member in ["component-options", "component-picker-needs-build"] {
        assert!(
            !bridge_src.contains(member),
            "`{member}` belongs to InspectorContract, not to the shared EditorBridge"
        );
    }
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
    for source in [super::main_ui_source(), super::dock_region_ui_source()] {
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
            "material creation must be absent without acacia-rendering"
        );
        assert!(
            item_has_presence_condition(
                source,
                "New Animation Clip",
                "EditorBridge.can-create-animation-clip"
            ),
            "animation clip creation must be absent without acacia-animation3d"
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
            "primitive mesh creation must be absent without acacia-rendering3d"
        );
    }
    let asset_actions_src = include_str!("../../app/asset_actions.rs");
    let asset_create_actions_src = include_str!("../../app/asset_create_actions.rs");
    let asset_create_core_src = include_str!("../../app/asset_create_actions/core.rs");
    let asset_create_packages_src = include_str!("../../app/asset_create_actions/packages.rs");
    assert!(
        asset_actions_src.contains("wire_asset_create_actions(surface, actions);"),
        "generic asset actions must delegate create-menu wiring to asset_create_actions"
    );
    assert!(
        asset_create_actions_src
            .contains("core::wire_core_asset_create_actions(surface, actions);")
            && asset_create_actions_src
                .contains("packages::wire_package_asset_create_actions(surface, actions);"),
        "asset create coordinator must delegate core and package create callbacks"
    );
    assert!(
        !asset_actions_src.contains("play_backend")
            && !asset_create_actions_src.contains("play_backend")
            && !asset_actions_src.contains("playing: &Rc<RefCell<bool>>")
            && !asset_create_actions_src.contains("playing: &Rc<RefCell<bool>>")
            && !asset_actions_src.contains("Rc<RefCell<PlaySessionState>>")
            && !asset_create_actions_src.contains("Rc<RefCell<PlaySessionState>>"),
        "asset creation wiring must obtain play state only through the EditorSession"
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
    for (feature, callback) in [
        ("editor-package-acacia-rendering", "on_create_material"),
        (
            "editor-package-acacia-rendering3d",
            "on_create_primitive_mesh",
        ),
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
        // The gated install above is now the ONLY one: every window runs the same
        // registry, so a second install site would be a second, ungated gate.
        assert_eq!(
            asset_create_packages_src.matches(callback).count(),
            1,
            "package-gated create callback `{callback}` must have exactly one install site"
        );
    }
}

#[test]
fn package_capability_sync_sets_asset_creation_flags() {
    let temp = tempfile::tempdir().unwrap();
    write_package_test_project(
        temp.path(),
        &["acacia-rendering2d", "acacia-ui", "acacia-graph"],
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
            "acacia-rendering3d",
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

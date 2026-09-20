use super::*;

pub(super) fn seed_editor_bridge(ui: &MainWindow) {
    let bridge = ui.global::<EditorBridge>();
    let inspector = ui.global::<InspectorContract>();
    let viewport = ui.global::<ViewportContract>();
    bridge.set_project_name(s("chess"));
    viewport.set_active_tool(1);
    bridge.set_has_selection(true);
    bridge.set_selected_node_id(s("white-king"));
    bridge.set_selected_node_name(s("WhiteKing"));
    bridge.set_has_inspector_selection(true);
    bridge.set_inspector_target_id(s("white-king"));
    bridge.set_inspector_target_name(s("WhiteKing"));
    inspector.set_inspector_target_kind(s(""));
    inspector.set_inspector_target_source(s("World Node"));
    bridge.set_inspector_selection_count(1);
    bridge.set_inspector_target_type(s("node"));
    bridge.set_inspector_can_rename(true);
    inspector.set_inspector_target_enabled(true);
    inspector.set_inspector_locked(false);
    inspector.set_inspector_debug(false);
    bridge.set_can_save(true);
    bridge.set_can_undo(true);
    bridge.set_viewport_status(s("Editor camera  |  persp  |  1 selected"));
}

/// Flips the inspector target to a material asset for the asset-inspection
/// shot: the rows route their commits to `edit-asset-field` because
/// `inspector-target-type == "asset"`.
pub(super) fn seed_material_asset_target(ui: &MainWindow) {
    let bridge = ui.global::<EditorBridge>();
    let inspector = ui.global::<InspectorContract>();
    bridge.set_inspector_target_id(s("mat-marble"));
    bridge.set_inspector_target_name(s("Marble"));
    bridge.set_inspector_target_type(s("asset"));
    bridge.set_inspector_selection_count(1);
    bridge.set_inspector_can_rename(true);
    inspector.set_inspector_target_kind(s("material"));
    inspector.set_inspector_target_icon(s(acacia_editor::presentation::assets::asset_kind_icon(
        "material",
    )));
    inspector.set_inspector_target_source(s("Asset"));
    inspector.set_inspector_has_enabled_toggle(false);
}

/// Flips the inspector to the project-settings target (empty id, "Project
/// Settings" header) for the settings shot: the rows route their commits to
/// `edit-project-setting` because `inspector-target-type ==
/// "project-settings"`.
pub(super) fn seed_project_settings_target(ui: &MainWindow) {
    let bridge = ui.global::<EditorBridge>();
    let inspector = ui.global::<InspectorContract>();
    bridge.set_inspector_target_id(s(""));
    bridge.set_inspector_target_name(s("Project Settings"));
    bridge.set_inspector_target_type(s("project-settings"));
    bridge.set_inspector_selection_count(0);
    bridge.set_inspector_can_rename(false);
    inspector.set_inspector_target_kind(s(""));
    inspector.set_inspector_target_source(s("Project"));
    inspector.set_inspector_has_enabled_toggle(false);
}

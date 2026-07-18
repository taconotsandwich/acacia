use super::*;

pub(super) fn seed_editor_bridge(ui: &MainWindow) {
    let bridge = ui.global::<EditorBridge>();
    bridge.set_project_name(s("chess"));
    bridge.set_active_tool(1);
    bridge.set_has_selection(true);
    bridge.set_selected_node_id(s("white-king"));
    bridge.set_selected_node_name(s("WhiteKing"));
    bridge.set_has_inspector_selection(true);
    bridge.set_inspector_target_id(s("white-king"));
    bridge.set_inspector_target_name(s("WhiteKing"));
    bridge.set_inspector_target_kind(s(""));
    bridge.set_inspector_target_source(s("World Node"));
    bridge.set_inspector_selection_count(1);
    bridge.set_inspector_target_type(s("node"));
    bridge.set_inspector_can_rename(true);
    bridge.set_inspector_target_enabled(true);
    bridge.set_inspector_locked(false);
    bridge.set_inspector_debug(false);
    bridge.set_can_save(true);
    bridge.set_can_undo(true);
    bridge.set_viewport_status(s("Editor camera  |  persp  |  1 selected"));
}

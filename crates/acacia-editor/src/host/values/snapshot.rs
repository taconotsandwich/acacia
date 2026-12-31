use crate::{
    host::values::object,
    presentation::play::play_session_state_label,
    session::{PlayAwaitedValue, PlayInstanceStatus},
    state::{
        AssetEntry, ConsoleEntry, EditorDiagnostic, EditorDiagnosticScope, EditorPanelSnapshot, InspectorField, Node,
        console_entries_with_diagnostics,
    },
};
use acacia_editor_protocol::EditorHostValue;

pub(crate) fn snapshot_value(snapshot: &EditorPanelSnapshot) -> EditorHostValue {
    object([
        ("projectName", snapshot.project_name.clone().into()),
        ("projectPath", snapshot.project_path.clone().into()),
        (
            "nodes",
            EditorHostValue::List(
                snapshot
                    .nodes
                    .iter()
                    .map(|node| world_node_value(Node::clone(node)))
                    .collect(),
            ),
        ),
        (
            "inspectorFields",
            EditorHostValue::List(
                snapshot
                    .inspector_fields
                    .clone()
                    .into_iter()
                    .map(inspector_field_value)
                    .collect(),
            ),
        ),
        (
            "assets",
            EditorHostValue::List(snapshot.assets.iter().cloned().map(asset_value).collect()),
        ),
        (
            "consoleEntries",
            EditorHostValue::List(
                console_entries_with_diagnostics(snapshot)
                    .into_iter()
                    .map(console_entry_value)
                    .collect(),
            ),
        ),
        (
            "diagnostics",
            EditorHostValue::List(snapshot.diagnostics.clone().into_iter().map(diagnostic_value).collect()),
        ),
        (
            "nodeDiagnostics",
            EditorHostValue::List(
                snapshot
                    .diagnostics
                    .iter()
                    .filter(|diagnostic| diagnostic.node_id().is_some())
                    .cloned()
                    .map(diagnostic_value)
                    .collect(),
            ),
        ),
        ("selectedNodeId", snapshot.selected_node_id.clone().into()),
        ("selectedNodeName", snapshot.selected_node_name.clone().into()),
        ("selectedNodePosition", snapshot.selected_node_position.clone().into()),
        ("selectedNodeRotation", snapshot.selected_node_rotation.clone().into()),
        ("selectedNodeScale", snapshot.selected_node_scale.clone().into()),
        ("selectedAssetId", snapshot.selected_asset_id.clone().into()),
        ("inspectorTargetId", snapshot.inspector_target_id.clone().into()),
        ("inspectorTargetType", snapshot.inspector_target_type.clone().into()),
        (
            "inspectorSelectionCount",
            (snapshot.inspector_selection_count as u64).into(),
        ),
        ("inspectorLocked", snapshot.inspector_locked.into()),
        ("inspectorDebug", snapshot.inspector_debug.into()),
        ("activeTool", snapshot.active_tool.as_str().into()),
        ("viewportStatus", snapshot.viewport_status.clone().into()),
        ("isWorldDirty", snapshot.is_world_dirty.into()),
        ("isAssetRegistryDirty", snapshot.is_asset_registry_dirty.into()),
        ("isProjectSettingsDirty", snapshot.is_project_settings_dirty.into()),
        ("areScriptsDirty", snapshot.are_scripts_dirty.into()),
        ("isProjectDirty", snapshot.is_project_dirty.into()),
        ("canSaveWorld", snapshot.can_save_world.into()),
        ("canUndo", snapshot.can_undo.into()),
        ("canRedo", snapshot.can_redo.into()),
        ("undoLabel", snapshot.undo_label.clone().into()),
        ("redoLabel", snapshot.redo_label.clone().into()),
        (
            "playInstances",
            EditorHostValue::List(snapshot.play_instances.iter().map(play_instance_value).collect()),
        ),
        (
            "playFocus",
            snapshot
                .play_focus
                .map_or(EditorHostValue::Null, |index| (index as u64).into()),
        ),
    ])
}

fn play_instance_value(game: &PlayInstanceStatus) -> EditorHostValue {
    object([
        ("name", game.name.clone().into()),
        ("role", game.role.as_str().into()),
        ("state", play_session_state_label(game.state).into()),
        ("frame", game.frame.into()),
        ("view", game.view.as_str().into()),
        (
            "waitsFor",
            EditorHostValue::List(game.waits_for.iter().map(play_awaited_value).collect()),
        ),
    ])
}

/// Names the value a game waits for. The value itself can be a secret and
/// stays in the session.
fn play_awaited_value(awaited: &PlayAwaitedValue) -> EditorHostValue {
    object([
        ("instance", awaited.instance.clone().into()),
        ("key", awaited.key.clone().into()),
    ])
}

fn world_node_value(node: Node) -> EditorHostValue {
    object([
        ("node", node.id.into()),
        ("name", node.name.into()),
        (
            "parent",
            node.parent_id
                .map(EditorHostValue::String)
                .unwrap_or(EditorHostValue::Null),
        ),
        ("siblingIndex", EditorHostValue::I64(node.order.into())),
        ("isActive", node.active.into()),
        ("children", EditorHostValue::List(Vec::new())),
    ])
}

pub(crate) fn world_node_value_with_children(snapshot: &EditorPanelSnapshot, node: Node) -> EditorHostValue {
    let children = snapshot
        .nodes
        .iter()
        .filter(|child| child.parent_id.as_deref() == Some(node.id.as_str()))
        .map(|child| EditorHostValue::String(child.id.clone()))
        .collect();
    object([
        ("node", node.id.into()),
        ("name", node.name.into()),
        (
            "parent",
            node.parent_id
                .map(EditorHostValue::String)
                .unwrap_or(EditorHostValue::Null),
        ),
        ("siblingIndex", EditorHostValue::I64(node.order.into())),
        ("isActive", node.active.into()),
        ("children", EditorHostValue::List(children)),
    ])
}

pub(crate) fn asset_value(asset: AssetEntry) -> EditorHostValue {
    object([
        ("id", asset.id.into()),
        ("name", asset.name.into()),
        ("path", asset.path.into()),
        ("typeName", asset.kind.into()),
        (
            "labels",
            EditorHostValue::List(asset.labels.into_iter().map(EditorHostValue::String).collect()),
        ),
        ("lifecycleState", asset.lifecycle_state.label().into()),
    ])
}

fn inspector_field_value(field: InspectorField) -> EditorHostValue {
    object([
        ("group", field.group.into()),
        ("name", field.name.into()),
        ("value", field.value.into()),
        ("editable", field.editable.into()),
        ("fieldKey", field.field_key.into()),
        ("component", field.component.into()),
        ("editorKind", field.editor_kind.into()),
        (
            "enumVariants",
            EditorHostValue::List(field.enum_variants.into_iter().map(EditorHostValue::String).collect()),
        ),
        ("isScript", field.is_script.into()),
        ("arrayIndex", EditorHostValue::I64(field.array_index as i64)),
    ])
}

pub(crate) fn console_entry_value(entry: ConsoleEntry) -> EditorHostValue {
    object([
        ("level", entry.level.label().into()),
        ("message", entry.message.into()),
        ("source", entry.source.into()),
    ])
}

fn diagnostic_value(diagnostic: EditorDiagnostic) -> EditorHostValue {
    let (node_id, node_name, asset_id, asset_path) = match &diagnostic.scope {
        EditorDiagnosticScope::Node { node_id, node_name } => {
            (node_id.clone(), node_name.clone(), String::new(), String::new())
        }
        EditorDiagnosticScope::Asset {
            asset_id, asset_path, ..
        } => (String::new(), String::new(), asset_id.clone(), asset_path.clone()),
        EditorDiagnosticScope::Project => (String::new(), String::new(), String::new(), String::new()),
    };
    object([
        ("code", diagnostic.code.label().into()),
        ("severity", diagnostic.severity.label().into()),
        ("scope", diagnostic.scope_label().into()),
        ("source", diagnostic.source.into()),
        ("subject", diagnostic.subject.into()),
        ("message", diagnostic.message.into()),
        ("remedy", diagnostic.remedy.unwrap_or_default().into()),
        ("nodeId", node_id.into()),
        ("nodeName", node_name.into()),
        ("assetId", asset_id.into()),
        ("assetPath", asset_path.into()),
    ])
}

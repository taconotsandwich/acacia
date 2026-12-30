#[path = "values/assets.rs"]
mod assets;
#[path = "values/commands.rs"]
mod commands;
#[path = "values/navigation.rs"]
mod navigation;
#[path = "values/node_snapshot.rs"]
mod node_snapshot;
#[path = "values/runtime.rs"]
mod runtime;
#[path = "values/scripts.rs"]
mod scripts;
#[path = "values/snapshot.rs"]
mod snapshot;

pub use assets::{AssetImportRequest, asset_import_report, asset_import_request};
pub(crate) use assets::{
    asset_by_id, asset_by_path, asset_folder_path_allow_root, asset_preview_dimensions, read_editor_import_manifest,
};
pub use commands::command_response;
pub use navigation::{NavBakeRequest, nav_bake_message, nav_bake_report_value, nav_bake_request};
pub(crate) use node_snapshot::{node_snapshot_from_value, node_snapshot_value};
pub(crate) use runtime::render_frame_value;
pub(crate) use scripts::{parse_script_change_policy, script_change_policy_label, script_reload_state_label};
pub(crate) use snapshot::{asset_value, console_entry_value, snapshot_value, world_node_value_with_children};

use crate::session::EditorSession;
use crate::state::EditorPanelSnapshot;

use acacia_editor_protocol::viewport::SnapSettings;
use acacia_editor_protocol::{EditorHostResponse, EditorHostValue};

/// Convert the session's world viewport snap tuple into wire [`SnapSettings`].
pub fn viewport_snap_settings(session: &EditorSession) -> SnapSettings {
    session.viewport_snapping().map_or_else(
        SnapSettings::default,
        |(enabled, [move_step, rotate_degrees, scale_step])| SnapSettings {
            enabled,
            move_step,
            rotate_degrees,
            scale_step,
        },
    )
}

pub(crate) fn node_file_to_host_value(node_file: &acacia_node::NodeFile) -> EditorHostValue {
    match serde_json::to_value(node_file) {
        Ok(value) => EditorHostValue::from_json(value),
        Err(_) => EditorHostValue::Null,
    }
}

pub(crate) fn nullable_string_response(value: String) -> EditorHostResponse {
    if value.is_empty() {
        EditorHostResponse::success(Some(EditorHostValue::Null))
    } else {
        EditorHostResponse::success(Some(value.into()))
    }
}

pub(crate) fn session_value(snapshot: &EditorPanelSnapshot, play_mode_state: &str) -> EditorHostValue {
    object([
        ("projectPath", snapshot.project_path.clone().into()),
        ("projectName", snapshot.project_name.clone().into()),
        ("engineVersion", env!("CARGO_PKG_VERSION").into()),
        ("isDirty", snapshot.is_project_dirty.into()),
        ("playModeState", play_mode_state.to_string().into()),
    ])
}

pub(crate) fn asset_refresh_outcome_value(outcome: crate::project::ProjectAssetRefreshOutcome) -> EditorHostValue {
    object([
        ("assetCount", EditorHostValue::I64(outcome.asset_count as i64)),
        ("staleCount", EditorHostValue::I64(outcome.stale_count as i64)),
        ("importedCount", EditorHostValue::I64(outcome.imported_count as i64)),
    ])
}

pub(crate) fn console_command_value(
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    usage: &'static str,
) -> EditorHostValue {
    object([
        ("id", id.into()),
        ("displayName", display_name.into()),
        ("description", description.into()),
        ("usage", usage.into()),
    ])
}

pub(crate) fn console_command_result_value(success: bool, message: impl Into<String>) -> EditorHostValue {
    let message = message.into();
    object([("success", success.into()), ("message", message.into())])
}

pub(crate) fn console_level_rank(level: &str) -> Option<u8> {
    match level {
        "Info" => Some(1),
        "Warn" => Some(2),
        "Error" => Some(3),
        _ => None,
    }
}

pub(crate) fn importer_descriptor_value(descriptor: acacia_import::ImporterMetadata) -> EditorHostValue {
    object([
        ("id", descriptor.id.into()),
        ("algorithmVersion", descriptor.algorithm_version.into()),
        ("package", descriptor.package.into()),
        (
            "extensions",
            EditorHostValue::List(descriptor.extensions.into_iter().map(EditorHostValue::String).collect()),
        ),
    ])
}

pub fn object(entries: impl IntoIterator<Item = (&'static str, EditorHostValue)>) -> EditorHostValue {
    EditorHostValue::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

#[cfg(test)]
#[path = "../tests/host/values/mod.rs"]
mod tests;

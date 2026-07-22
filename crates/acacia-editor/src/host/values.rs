#[path = "values/assets.rs"]
mod assets;
#[path = "values/commands.rs"]
mod commands;
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
#[path = "values/navigation.rs"]
mod navigation;
#[path = "values/runtime.rs"]
mod runtime;
#[path = "values/scripts.rs"]
mod scripts;
#[path = "values/snapshot.rs"]
mod snapshot;

pub(crate) use assets::{
    asset_by_id, asset_by_path, asset_folder_path, asset_folder_path_allow_root,
    asset_preview_dimensions, read_editor_import_manifest,
};
pub use commands::command_response;
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
pub(crate) use navigation::{f32_list_arg, nav_bake_report_value, optional_f32_arg, u32_list_arg};
pub(crate) use runtime::render_frame_value;
pub(crate) use scripts::{
    parse_script_change_policy, script_change_policy_label, script_reload_result_value,
    script_reload_state_label,
};
pub(crate) use snapshot::{
    asset_value, console_entry_value, snapshot_value, world_node_value_with_children,
};

use crate::{
    recent::{
        LauncherProjectResult, LauncherServiceError, RecentProjectEntry, RecentProjectStatus,
    },
    session::EditorJobSnapshot,
    state::EditorPanelSnapshot,
};

use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse, EditorHostValue};

pub(crate) fn node_file_to_host_value(node_file: &acacia_node::NodeFile) -> EditorHostValue {
    match serde_json::to_value(node_file) {
        Ok(value) => EditorHostValue::from_json(value),
        Err(_) => EditorHostValue::Null,
    }
}

pub(crate) fn launcher_error_response(
    prefix: &str,
    err: LauncherServiceError,
) -> EditorHostResponse {
    let kind = match err {
        LauncherServiceError::EmptyPath | LauncherServiceError::InvalidPath(_) => {
            EditorHostErrorKind::Validation
        }
        LauncherServiceError::Project(_) | LauncherServiceError::Manifest(_) => {
            EditorHostErrorKind::Project
        }
        LauncherServiceError::Io(_) => EditorHostErrorKind::Io,
    };
    EditorHostResponse::error(kind, format!("{prefix}: {err}"))
}

pub(crate) fn nullable_string_response(value: String) -> EditorHostResponse {
    if value.is_empty() {
        EditorHostResponse::success(Some(EditorHostValue::Null))
    } else {
        EditorHostResponse::success(Some(value.into()))
    }
}

pub(crate) fn session_value(
    snapshot: &EditorPanelSnapshot,
    play_mode_state: &str,
) -> EditorHostValue {
    object([
        ("projectPath", snapshot.project_path.clone().into()),
        ("projectName", snapshot.project_name.clone().into()),
        ("engineVersion", env!("CARGO_PKG_VERSION").into()),
        ("isDirty", snapshot.is_project_dirty.into()),
        ("playModeState", play_mode_state.to_string().into()),
    ])
}

pub(crate) fn asset_refresh_outcome_value(
    outcome: crate::project::ProjectAssetRefreshOutcome,
) -> EditorHostValue {
    object([
        (
            "assetCount",
            EditorHostValue::I64(outcome.asset_count as i64),
        ),
        (
            "staleCount",
            EditorHostValue::I64(outcome.stale_count as i64),
        ),
        (
            "importedCount",
            EditorHostValue::I64(outcome.imported_count as i64),
        ),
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

pub(crate) fn console_command_result_value(
    success: bool,
    message: impl Into<String>,
) -> EditorHostValue {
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

pub(crate) fn importer_descriptor_value(
    descriptor: acacia_import::ImporterDescriptor,
) -> EditorHostValue {
    let stage = match descriptor.stage {
        acacia_asset::ImportStage::Source => "source",
        acacia_asset::ImportStage::Aggregate => "aggregate",
    };
    object([
        ("id", descriptor.id.into()),
        ("algorithmVersion", descriptor.algorithm_version.into()),
        ("package", descriptor.package.into()),
        (
            "extensions",
            EditorHostValue::List(
                descriptor
                    .extensions
                    .into_iter()
                    .map(EditorHostValue::String)
                    .collect(),
            ),
        ),
        ("stage", stage.into()),
    ])
}

pub(crate) fn recent_project_value(project: RecentProjectEntry) -> EditorHostValue {
    object([("name", project.name.into()), ("path", project.path.into())])
}

pub(crate) fn launcher_settings_value() -> EditorHostValue {
    let default_project_directory = dirs::document_dir()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
        .display()
        .to_string();
    object([
        ("defaultProjectDirectory", default_project_directory.into()),
        ("theme", "System".into()),
    ])
}

pub(crate) fn launcher_project_status_value(
    status: RecentProjectStatus,
    name: String,
    engine_version: String,
) -> EditorHostValue {
    let (kind, message) = match status {
        RecentProjectStatus::Valid => ("Valid", "Project is valid."),
        RecentProjectStatus::DirectoryMissing => {
            ("DirectoryMissing", "Project directory is missing.")
        }
        RecentProjectStatus::ManifestMissing => ("ManifestMissing", "Project manifest is missing."),
        RecentProjectStatus::ManifestInvalid => ("ManifestInvalid", "Project manifest is invalid."),
    };
    object([
        ("kind", kind.into()),
        ("name", name.into()),
        ("engineVersion", engine_version.into()),
        ("message", message.into()),
    ])
}

pub(crate) fn launcher_project_info_value(project: RecentProjectEntry) -> EditorHostValue {
    object([
        ("path", project.path.into()),
        ("name", project.name.into()),
        ("engineVersion", env!("CARGO_PKG_VERSION").into()),
        ("lastOpened", "1970-01-01T00:00:00+00:00".into()),
        ("status", "Valid".into()),
    ])
}

pub(crate) fn launcher_project_result_value(result: LauncherProjectResult) -> EditorHostValue {
    object([
        ("action", format!("{:?}", result.action).into()),
        (
            "project",
            result
                .project
                .map(recent_project_value)
                .unwrap_or(EditorHostValue::Null),
        ),
        (
            "recentProjects",
            EditorHostValue::List(
                result
                    .recent_projects
                    .into_iter()
                    .map(recent_project_value)
                    .collect(),
            ),
        ),
        ("message", result.message.into()),
    ])
}

pub(crate) fn job_value(job: EditorJobSnapshot) -> EditorHostValue {
    object([
        ("id", job.id.as_u64().into()),
        ("kind", format!("{:?}", job.kind).into()),
        ("label", job.label.into()),
        ("status", format!("{:?}", job.status).into()),
        ("progressPercent", u64::from(job.progress_percent).into()),
        ("message", job.message.into()),
    ])
}

pub(crate) fn object(
    entries: impl IntoIterator<Item = (&'static str, EditorHostValue)>,
) -> EditorHostValue {
    EditorHostValue::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::console_level_rank;

    #[test]
    fn console_level_rank_accepts_only_canonical_levels() {
        assert_eq!(console_level_rank("Info"), Some(1));
        assert_eq!(console_level_rank("Warn"), Some(2));
        assert_eq!(console_level_rank("Error"), Some(3));

        for alias in ["Verbose", "Log", "Warning", "Assert"] {
            assert_eq!(console_level_rank(alias), None, "accepted alias {alias}");
        }
    }
}

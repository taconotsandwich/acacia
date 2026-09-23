use super::fault;
use super::protocol::{DriverErrorCode, DriverErrorProjection, HierarchyCallbackRequest};
use acacia_editor::session::{EditorCommandStatus, EditorSession};
use acacia_project::manifest::ProjectManifest;
use std::path::{Component, Path, PathBuf};

pub(super) fn validate_paths(
    request: &HierarchyCallbackRequest,
) -> Result<(PathBuf, PathBuf), DriverErrorProjection> {
    if !request.project_root.is_absolute() {
        return Err(fault(
            DriverErrorCode::InvalidProjectRoot,
            "projectRoot must be absolute",
        ));
    }
    let project_root = request.project_root.canonicalize().map_err(|error| {
        fault(
            DriverErrorCode::InvalidProjectRoot,
            format!(
                "failed to canonicalize '{}': {error}",
                request.project_root.display()
            ),
        )
    })?;
    if project_root != request.project_root {
        return Err(fault(
            DriverErrorCode::InvalidProjectRoot,
            format!(
                "projectRoot must already be canonical: expected '{}'",
                project_root.display()
            ),
        ));
    }
    if !project_root.is_dir() {
        return Err(fault(
            DriverErrorCode::InvalidProjectRoot,
            "projectRoot must name a directory",
        ));
    }
    let manifest = ProjectManifest::load(&project_root).map_err(|error| {
        fault(
            DriverErrorCode::InvalidProjectRoot,
            format!("failed to load project manifest: {error}"),
        )
    })?;
    let startup_world = manifest.build.startup_world.as_deref().ok_or_else(|| {
        fault(
            DriverErrorCode::InvalidWorldPath,
            "project manifest has no startup world",
        )
    })?;
    if Path::new(startup_world) != request.world_relative_path {
        return Err(fault(
            DriverErrorCode::InvalidWorldPath,
            format!("worldRelativePath must equal the manifest startup world '{startup_world}'"),
        ));
    }
    if request.world_relative_path.is_absolute()
        || request
            .world_relative_path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(fault(
            DriverErrorCode::InvalidWorldPath,
            "worldRelativePath must contain only normal relative components",
        ));
    }
    let world_path = project_root
        .join(&request.world_relative_path)
        .canonicalize()
        .map_err(|error| {
            fault(
                DriverErrorCode::InvalidWorldPath,
                format!(
                    "failed to canonicalize '{}': {error}",
                    request.world_relative_path.display()
                ),
            )
        })?;
    if !world_path.starts_with(&project_root) || !world_path.is_file() {
        return Err(fault(
            DriverErrorCode::InvalidWorldPath,
            "worldRelativePath must resolve to a regular file inside projectRoot",
        ));
    }
    Ok((project_root, world_path))
}

pub(super) fn apply_initial_selection(
    session: &mut EditorSession,
    selected_node_id: Option<&str>,
) -> Result<(), DriverErrorProjection> {
    let Some(selected_node_id) = selected_node_id else {
        return Ok(());
    };
    if !session
        .snapshot()
        .nodes
        .iter()
        .any(|node| node.id == selected_node_id)
    {
        return Err(fault(
            DriverErrorCode::SelectionSetupFailed,
            format!("selected node '{selected_node_id}' does not exist"),
        ));
    }
    let result = session.select_node(selected_node_id);
    if result.status != EditorCommandStatus::Succeeded {
        return Err(fault(
            DriverErrorCode::SelectionSetupFailed,
            format!(
                "failed to select node '{selected_node_id}': {}",
                result.message
            ),
        ));
    }
    Ok(())
}

pub(super) fn validate_node_ids(
    session: &EditorSession,
    request: &HierarchyCallbackRequest,
) -> Result<(), DriverErrorProjection> {
    let snapshot = session.snapshot();
    for (label, id) in [
        ("sourceId", request.source_id.as_str()),
        ("targetId", request.target_id.as_str()),
    ] {
        if !snapshot.nodes.iter().any(|node| node.id == id) {
            return Err(fault(
                DriverErrorCode::CallbackTargetMissing,
                format!("{label} node '{id}' does not exist"),
            ));
        }
    }
    Ok(())
}

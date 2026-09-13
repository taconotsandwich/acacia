use std::path::Path;

use acacia_editor::project_capabilities::{
    editor_package_capabilities_for_project, enabled_build_targets_for_project,
    navigation_overlay_capability_for_project, render_authoring_capabilities_for_project,
};
use acacia_editor::state::NodeDimension;
use acacia_engine_packages::{platform_build_target, PlatformBuildTargetSpec};

use crate::{BuildContract, EditorBridge, ViewportContract};

use super::model_helpers::string_model;

fn build_target_labels_for_project(project_root: &Path) -> Result<Vec<String>, String> {
    Ok(enabled_build_targets_for_project(project_root)?
        .iter()
        .map(|target| target.label.to_string())
        .collect())
}

pub(super) fn build_target_for_project(
    project_root: &Path,
    index: i32,
) -> Result<&'static PlatformBuildTargetSpec, String> {
    let targets = enabled_build_targets_for_project(project_root)?;
    let index = usize::try_from(index)
        .map_err(|_| format!("build target index {index} is out of range"))?;
    targets
        .get(index)
        .copied()
        .ok_or_else(|| format!("build target index {index} is out of range"))
}

pub(super) fn sync_package_capabilities_for_project(
    bridge: &EditorBridge,
    viewport: &ViewportContract,
    build: &BuildContract,
    project_root: &Path,
) {
    sync_render_authoring_capabilities_for_project(bridge, viewport, project_root);
    sync_build_targets_for_project(bridge, build, project_root);

    let capabilities = editor_package_capabilities_for_project(project_root);
    bridge.set_can_create_material(capabilities.can_create_material);
    bridge.set_can_create_shader_graph(capabilities.can_create_shader_graph);
    bridge.set_can_create_animation_clip(capabilities.can_create_animation_clip);
    bridge.set_can_create_timeline(capabilities.can_create_timeline);
    bridge.set_can_create_ui_document(capabilities.can_create_ui_document);
    bridge.set_can_create_primitive_mesh(capabilities.can_create_primitive_mesh);
}

pub(super) fn sync_build_targets_for_project(
    bridge: &EditorBridge,
    build: &BuildContract,
    project_root: &Path,
) {
    let capabilities = editor_package_capabilities_for_project(project_root);
    bridge.set_can_open_build_window(capabilities.can_open_build_window);
    let labels = build_target_labels_for_project(project_root).unwrap_or_default();
    build.set_build_targets(string_model(labels));
    let host_index = host_target_index(project_root).unwrap_or(0);
    build.set_build_target_index(host_index);
    let run_supported = build_target_for_project(project_root, host_index)
        .map(|target| target.run_supported)
        .unwrap_or(false);
    build.set_build_run_supported(run_supported);
}

fn sync_render_authoring_capabilities_for_project(
    bridge: &EditorBridge,
    viewport: &ViewportContract,
    project_root: &Path,
) {
    let (can_use_view_mode, can_create_2d, can_create_3d) =
        render_authoring_capabilities_for_project(project_root).unwrap_or((false, false, false));
    let can_use_navigation_overlay =
        navigation_overlay_capability_for_project(project_root).unwrap_or(false);
    viewport.set_can_use_render_view_mode(can_use_view_mode);
    bridge.set_can_create_world_2d(can_create_2d);
    bridge.set_can_create_world_3d(can_create_3d);
    viewport.set_can_use_navigation_overlay(can_use_navigation_overlay);
    if !can_use_navigation_overlay {
        viewport.set_navigation_overlay_visible(false);
    }
}

pub(super) fn can_create_world_dimension(bridge: &EditorBridge, dimension: NodeDimension) -> bool {
    match dimension {
        NodeDimension::General => true,
        NodeDimension::D2 => bridge.get_can_create_world_2d(),
        NodeDimension::D3 => bridge.get_can_create_world_3d(),
    }
}

pub(super) fn dimension_title(dimension: NodeDimension) -> &'static str {
    match dimension {
        NodeDimension::General => "General",
        NodeDimension::D2 => "2D",
        NodeDimension::D3 => "3D",
    }
}

/// The host platform's `acacia` build target token.
pub(super) fn host_target_token() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// The dropdown index of the host platform's desktop target. The Build window
/// defaults to it so a build targets the host machine rather than the first
/// dropdown entry (Windows) when the user does not change the selection.
pub(super) fn host_target_index(project_root: &Path) -> Option<i32> {
    let host = host_target_token();
    let targets = enabled_build_targets_for_project(project_root).ok()?;
    targets
        .iter()
        .position(|t| t.token == host)
        .map(|i| i as i32)
        .or_else(|| {
            targets
                .first()
                .and_then(|target| platform_build_target(target.token))
                .map(|_| 0)
        })
}

pub(super) fn initial_panel_availability(
    project_root: &Path,
) -> acacia_editor::panels::PanelAvailability {
    acacia_editor::project_capabilities::panel_availability_for_project(project_root)
        .unwrap_or_else(|err| {
            tracing::error!("failed to resolve editor package panels: {err}");
            let core = acacia_engine_packages::resolve_engine_packages(std::iter::empty::<&str>())
                .expect("required editor packages resolve");
            acacia_editor::panels::PanelAvailability::for_packages(&core)
        })
}

use std::path::Path;

use acacia_editor::panels::PanelAvailability;
use acacia_editor::state::NodeDimension;
use acacia_engine_packages::{
    enabled_platform_build_targets, platform_build_target, PlatformBuildTargetSpec,
    ResolvedEnginePackages, PLATFORM_BUILD_PACKAGE,
};
use acacia_project::manifest::ProjectManifest;

use crate::{BuildContract, EditorBridge, ViewportContract};

use super::model_helpers::string_model;

pub(super) fn enabled_build_targets_for_project(
    project_root: &Path,
) -> Result<Vec<&'static PlatformBuildTargetSpec>, String> {
    let manifest = ProjectManifest::load(project_root).map_err(|err| err.to_string())?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| err.to_string())?;
    Ok(enabled_platform_build_targets(&packages))
}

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

fn resolved_engine_packages_for_project(
    project_root: &Path,
) -> Result<ResolvedEnginePackages, String> {
    let manifest = ProjectManifest::load(project_root).map_err(|err| err.to_string())?;
    manifest
        .resolve_engine_packages()
        .map_err(|err| err.to_string())
}

pub(super) fn panel_availability_for_project(project_root: &Path) -> PanelAvailability {
    resolved_engine_packages_for_project(project_root)
        .map(|packages| PanelAvailability::for_packages(&packages))
        .unwrap_or_else(|err| {
            tracing::error!("failed to resolve editor package panels: {err}");
            let core = acacia_engine_packages::resolve_engine_packages(std::iter::empty::<&str>())
                .expect("required editor packages resolve");
            PanelAvailability::for_packages(&core)
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct EditorPackageCapabilities {
    pub(super) can_open_build_window: bool,
    pub(super) can_create_material: bool,
    pub(super) can_create_shader_graph: bool,
    pub(super) can_create_animation_clip: bool,
    pub(super) can_create_timeline: bool,
    pub(super) can_create_ui_document: bool,
    pub(super) can_create_primitive_mesh: bool,
}

pub(super) fn editor_package_capabilities_for_project(
    project_root: &Path,
) -> EditorPackageCapabilities {
    let Ok(packages) = resolved_engine_packages_for_project(project_root) else {
        return EditorPackageCapabilities::default();
    };
    EditorPackageCapabilities {
        can_open_build_window: packages.contains(PLATFORM_BUILD_PACKAGE),
        can_create_material: packages.contains("acacia-rendering"),
        can_create_shader_graph: packages.contains("acacia-graph"),
        can_create_animation_clip: packages.contains("acacia-animation3d"),
        can_create_timeline: packages.contains("acacia-timeline"),
        can_create_ui_document: packages.contains("acacia-ui"),
        can_create_primitive_mesh: packages.contains("acacia-rendering3d"),
    }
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

fn navigation_overlay_capability_for_project(project_root: &Path) -> Result<bool, String> {
    let packages = resolved_engine_packages_for_project(project_root)?;
    Ok(packages_support_navigation_overlay(&packages))
}

fn packages_support_navigation_overlay(packages: &ResolvedEnginePackages) -> bool {
    packages.contains("acacia-rendering3d") && packages.contains("acacia-navigation3d")
}

pub(super) fn render_authoring_capabilities_for_project(
    project_root: &Path,
) -> Result<(bool, bool, bool), String> {
    let packages = resolved_engine_packages_for_project(project_root)?;
    Ok((
        packages.contains("acacia-rendering"),
        packages.contains("acacia-rendering2d"),
        packages.contains("acacia-rendering3d"),
    ))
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

#[cfg(test)]
mod navigation_overlay_tests {
    use super::*;

    #[test]
    fn navigation_overlay_requires_navigation_and_3d_rendering() {
        let navigation_only =
            acacia_engine_packages::resolve_engine_packages(["acacia-navigation3d"]).unwrap();
        assert!(!packages_support_navigation_overlay(&navigation_only));

        let supported = acacia_engine_packages::resolve_engine_packages([
            "acacia-navigation3d",
            "acacia-rendering3d",
        ])
        .unwrap();
        assert!(packages_support_navigation_overlay(&supported));
    }
}

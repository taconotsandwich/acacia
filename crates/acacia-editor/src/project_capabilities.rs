use crate::panels::PanelAvailability;
use acacia_engine_packages::{
    PLATFORM_BUILD_PACKAGE, PlatformBuildTargetSpec, ResolvedEnginePackages, enabled_platform_build_targets,
};
use acacia_project::manifest::{ManifestError, ProjectManifest};
use std::path::Path;

pub fn enabled_build_targets_for_project(
    project_root: &Path,
) -> Result<Vec<&'static PlatformBuildTargetSpec>, ManifestError> {
    let packages = resolved_engine_packages_for_project(project_root)?;
    Ok(enabled_platform_build_targets(&packages))
}

pub(crate) fn resolved_engine_packages_for_project(
    project_root: &Path,
) -> Result<ResolvedEnginePackages, ManifestError> {
    let manifest = ProjectManifest::load(project_root)?;
    manifest.resolve_engine_packages()
}

pub fn panel_availability_for_project(project_root: &Path) -> Result<PanelAvailability, ManifestError> {
    let packages = resolved_engine_packages_for_project(project_root)?;
    Ok(PanelAvailability::for_packages(&packages))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditorPackageCapabilities {
    pub can_open_build_window: bool,
    pub can_create_material: bool,
    pub can_create_animation_clip: bool,
    pub can_create_sprite_clip: bool,
    pub can_create_timeline: bool,
    pub can_create_tween: bool,
    pub can_create_ui_document: bool,
    pub can_create_primitive_mesh: bool,
    pub can_create_terrain3d: bool,
}

pub fn editor_package_capabilities_for_project(project_root: &Path) -> EditorPackageCapabilities {
    let Ok(packages) = resolved_engine_packages_for_project(project_root) else {
        return EditorPackageCapabilities::default();
    };
    EditorPackageCapabilities {
        can_open_build_window: packages.contains(PLATFORM_BUILD_PACKAGE),
        can_create_material: packages.contains("acacia-rendering"),
        can_create_animation_clip: packages.contains("acacia-animation3d"),
        can_create_sprite_clip: packages.contains("acacia-animation2d"),
        can_create_timeline: packages.contains("acacia-timeline"),
        can_create_tween: packages.contains("acacia-tweening"),
        can_create_ui_document: packages.contains("acacia-ui"),
        can_create_primitive_mesh: packages.contains("acacia-rendering3d"),
        can_create_terrain3d: packages.contains("acacia-terrain3d"),
    }
}

pub fn navigation_overlay_capability_for_project(project_root: &Path) -> Result<bool, ManifestError> {
    let packages = resolved_engine_packages_for_project(project_root)?;
    Ok(packages_support_navigation_overlay(&packages))
}

fn packages_support_navigation_overlay(packages: &ResolvedEnginePackages) -> bool {
    packages.contains("acacia-rendering3d") && packages.contains("acacia-navigation3d")
}

pub fn render_authoring_capabilities_for_project(project_root: &Path) -> Result<(bool, bool, bool), ManifestError> {
    let packages = resolved_engine_packages_for_project(project_root)?;
    Ok((
        packages.contains("acacia-rendering"),
        packages.contains("acacia-rendering2d"),
        packages.contains("acacia-rendering3d"),
    ))
}

#[cfg(test)]
#[path = "tests/project_capabilities.rs"]
mod tests;

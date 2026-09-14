use std::path::Path;

use acacia_editor::project_capabilities::{
    editor_package_capabilities_for_project, navigation_overlay_capability_for_project,
    render_authoring_capabilities_for_project,
};
use acacia_editor::state::NodeDimension;

use crate::{EditorBridge, ViewportContract};

pub(super) fn sync_package_capabilities_for_project(
    bridge: &EditorBridge,
    viewport: &ViewportContract,
    project_root: &Path,
) {
    sync_render_authoring_capabilities_for_project(bridge, viewport, project_root);

    let capabilities = editor_package_capabilities_for_project(project_root);
    bridge.set_can_create_material(capabilities.can_create_material);
    bridge.set_can_create_shader_graph(capabilities.can_create_shader_graph);
    bridge.set_can_create_animation_clip(capabilities.can_create_animation_clip);
    bridge.set_can_create_timeline(capabilities.can_create_timeline);
    bridge.set_can_create_ui_document(capabilities.can_create_ui_document);
    bridge.set_can_create_primitive_mesh(capabilities.can_create_primitive_mesh);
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

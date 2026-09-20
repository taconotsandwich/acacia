use std::path::Path;

use acacia_editor::project_capabilities::{
    editor_package_capabilities_for_project, navigation_overlay_capability_for_project,
    render_authoring_capabilities_for_project,
};

use crate::{EditorBridge, ViewportContract};

pub(super) fn sync_package_capabilities_for_project(
    bridge: &EditorBridge,
    viewport: &ViewportContract,
    project_root: Option<&Path>,
) {
    sync_render_authoring_capabilities_for_project(bridge, viewport, project_root);

    let capabilities = project_root
        .map(editor_package_capabilities_for_project)
        .unwrap_or_default();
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
    project_root: Option<&Path>,
) {
    let (can_use_view_mode, can_create_2d, can_create_3d) = project_root
        .and_then(|root| render_authoring_capabilities_for_project(root).ok())
        .unwrap_or((false, false, false));
    let can_use_navigation_overlay = project_root
        .and_then(|root| navigation_overlay_capability_for_project(root).ok())
        .unwrap_or(false);
    viewport.set_can_use_render_view_mode(can_use_view_mode);
    bridge.set_can_create_world_2d(can_create_2d);
    bridge.set_can_create_world_3d(can_create_3d);
    viewport.set_can_use_navigation_overlay(can_use_navigation_overlay);
    if !can_use_navigation_overlay {
        viewport.set_navigation_overlay_visible(false);
    }
}

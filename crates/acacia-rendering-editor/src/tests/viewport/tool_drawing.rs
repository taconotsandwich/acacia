//! A renderer reading an imported cube mesh, and its first ready frame.

#[cfg(feature = "rendering3d-test-support")]
use std::path::Path;

#[cfg(feature = "rendering3d-test-support")]
use super::asset_hydration::record_import_output;
use super::*;

/// A renderer reading `project`'s import store, which holds a cube mesh.
#[cfg(feature = "rendering3d-test-support")]
pub fn renderer_with_cube(
    mut renderer: ViewportRenderer,
    project: &Path,
) -> (ViewportRenderer, AssetId) {
    let mesh = AssetId::new();
    record_import_output(
        project,
        mesh,
        &encode_mesh(&cube_mesh()).unwrap(),
        "acacia.mesh.mesh",
    );
    renderer
        .set_project_import_store(project.to_path_buf(), acacia_asset::ImportTarget::default())
        .unwrap();
    (renderer, mesh)
}

pub fn render_ready(renderer: &mut ViewportRenderer) -> Vec<u8> {
    let fallback = renderer.render();
    renderer
        .wait_for_pending_readback(acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT)
        .unwrap_or(fallback)
}

mod asset_hydration;
mod authoring_overlay;
mod capture;
mod capture_camera_effects;
mod display_and_camera;
mod gizmo;
mod navigation_and_guides;
mod preview_markers;
mod runtime_transforms;
mod selection_outline;
mod texture_presentation;
mod tool_drawing;
mod world_loading_canonical_fragment_tests;

mod agentic_offscreen;
mod app;
mod authored_renderer;

mod model_thumbnails;
mod readback_presentation;
mod render_tick_gpu;
mod startup;

use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering3d_editor::world_view::EditorOverlays3D;

/// The grid overlay entity the 3D view draws for `renderer`.
fn overlays(renderer: &ViewportRenderer) -> EditorOverlays3D {
    *renderer.app.world.resource::<EditorOverlays3D>()
}

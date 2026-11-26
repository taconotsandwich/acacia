use crate::tests::{px_value};
use acacia_ui_api::{UiEventId, UiEventPhase, UiPointerType, UiPropertyId};

// -----------------------------------------------------------------------
// Constrained-width text measurement during layout
// -----------------------------------------------------------------------

fn scaled_overlay_state(reference_resolution: [f32; 2]) -> MountedUiInstance {
    let document = crate::tests::document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    build_canvas_state_from_doc(
        &document,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ScaleWithScreenSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution,
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    )
}

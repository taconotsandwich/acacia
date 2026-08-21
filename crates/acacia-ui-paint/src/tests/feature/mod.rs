use super::render::{
    clamp_scissor_to_render_target, full_render_target_scissor, scale_scissor_to_target_rect,
};
use super::*;

fn entry(target_window: acacia_window::WindowId) -> UiCanvasDrawEntry {
    UiCanvasDrawEntry {
        entity: acacia_core::Entity::new(0, 1),
        target_window,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        view_index: 0,
        layout_size: [320.0, 180.0],
        screen_rect: None,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    }
}

#[test]
fn entries_match_only_the_current_render_window() {
    let primary = entry(PRIMARY_WINDOW_ID);
    let secondary = entry(acacia_window::WindowId(7));

    assert!(entry_targets_render_window(&primary, PRIMARY_WINDOW_ID));
    assert!(!entry_targets_render_window(&secondary, PRIMARY_WINDOW_ID));
    assert!(entry_targets_render_window(
        &secondary,
        acacia_window::WindowId(7)
    ));
}

#[test]
fn missing_current_render_window_defaults_to_primary() {
    let world = World::new();
    assert_eq!(current_render_window(&world), PRIMARY_WINDOW_ID);
}

#[test]
fn scissor_rects_are_clamped_to_the_render_target() {
    assert_eq!(
        clamp_scissor_to_render_target([0, 2, 392, 30], Some([0, 0, 390, 844])),
        Some([0, 2, 390, 30])
    );
    assert_eq!(
        clamp_scissor_to_render_target([400, 0, 10, 10], Some([0, 0, 320, 180])),
        None
    );
    assert_eq!(
        clamp_scissor_to_render_target([0, 200, 10, 10], Some([0, 0, 320, 180])),
        None
    );
    assert_eq!(
        clamp_scissor_to_render_target([4, 8, 16, 32], None),
        Some([4, 8, 16, 32])
    );
}

#[test]
fn unclipped_overlay_batches_restore_the_full_render_target_scissor() {
    assert_eq!(
        full_render_target_scissor(Some([0, 0, 1280, 720])),
        Some([0, 0, 1280, 720])
    );
    assert_eq!(full_render_target_scissor(Some([0, 0, 0, 720])), None);
    assert_eq!(full_render_target_scissor(None), None);
}

#[test]
fn scaled_scissor_rects_map_canvas_space_to_target_space() {
    assert_eq!(
        scale_scissor_to_target_rect(
            [480, 224, 96, 48],
            [0, 0, 600, 280],
            Some([0, 0, 600, 280]),
            [960.0, 448.0],
        ),
        Some([300, 140, 60, 30])
    );
}

#[test]
fn scaled_scissor_rects_map_canvas_space_to_offset_target_rect() {
    assert_eq!(
        scale_scissor_to_target_rect(
            [16, 16, 32, 32],
            [32, 0, 64, 64],
            Some([0, 0, 128, 64]),
            [64.0, 64.0],
        ),
        Some([48, 16, 32, 32])
    );
}

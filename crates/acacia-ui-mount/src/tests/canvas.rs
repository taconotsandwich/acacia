use super::*;
use crate::engine::UICanvasDocumentHandle;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::window_id_from_raw;
use acacia_core::engine::EntityBits;

#[test]
fn ui_canvas_default_builders_and_setters_round_trip() {
    let default = UICanvas::default();
    assert_eq!(default.document_id().id(), AssetId::NIL);
    assert_eq!(default.mode(), RenderMode::ScreenSpaceOverlay);
    assert_eq!(default.frame_mode(), CanvasFrameMode::Window);
    assert_eq!(default.scale_mode(), CanvasScaleMode::ConstantPixelSize);
    assert_eq!(default.target_window(), WindowId::PRIMARY);
    assert_eq!(default.sort_layer(), SortLayer::new(1));
    assert_eq!(default.sort_order(), SortOrder::new(0));
    assert_eq!(default.target_camera(), None);
    assert_eq!(default.world_placement(), None);
    assert_eq!(default.reference_resolution(), Vector2::new(960.0, 540.0));
    assert_eq!(default.screen_match_mode(), CanvasScreenMatchMode::MatchWidthOrHeight);
    assert_eq!(default.match_width_or_height(), 0.5);
    assert_eq!(default.pixels_per_unit(), 100.0);
    assert_eq!(default.world_size(), Vector2::new(1.0, 1.0));
    assert!(default.depth_test());
    assert!(!default.face_camera());
    assert_eq!(default.clock(), None);

    let doc_id = AssetId::new();
    let cam = acacia_render::engine::camera_ref_from_entity_unchecked(Entity::new(10, 1));
    let place = UIWorldPlacement::from_entity_unchecked(Entity::new(20, 1));
    let clock = ClockId::new("ui").expect("valid clock id");

    let built = UICanvas::default()
        .with_document_id_handle(Handle::new(doc_id))
        .with_mode(RenderMode::WorldSpace)
        .with_frame_mode(CanvasFrameMode::CameraFrame)
        .with_scale_mode(CanvasScaleMode::ScaleWithScreenSize)
        .with_target_window(window_id_from_raw(2))
        .with_sort_layer(SortLayer::new(3))
        .with_sort_order(SortOrder::new(-4))
        .with_target_camera(Some(cam))
        .with_world_placement(Some(place))
        .with_reference_resolution(Vector2::new(1280.0, 720.0))
        .with_screen_match_mode(CanvasScreenMatchMode::Expand)
        .with_match_width_or_height(0.25)
        .with_pixels_per_unit(64.0)
        .with_world_size(Vector2::new(3.0, 2.0))
        .with_depth_test(false)
        .with_face_camera(true)
        .with_clock(Some(clock));

    assert_eq!(built.document_id().id(), doc_id);
    assert_eq!(built.mode(), RenderMode::WorldSpace);
    assert_eq!(built.frame_mode(), CanvasFrameMode::CameraFrame);
    assert_eq!(built.scale_mode(), CanvasScaleMode::ScaleWithScreenSize);
    assert_eq!(built.target_window(), window_id_from_raw(2));
    assert_eq!(built.sort_layer(), SortLayer::new(3));
    assert_eq!(built.sort_order(), SortOrder::new(-4));
    assert_eq!(built.target_camera(), Some(cam));
    assert_eq!(built.world_placement(), Some(place));
    assert_eq!(built.reference_resolution(), Vector2::new(1280.0, 720.0));
    assert_eq!(built.screen_match_mode(), CanvasScreenMatchMode::Expand);
    assert_eq!(built.match_width_or_height(), 0.25);
    assert_eq!(built.pixels_per_unit(), 64.0);
    assert_eq!(built.world_size(), Vector2::new(3.0, 2.0));
    assert!(!built.depth_test());
    assert!(built.face_camera());
    assert_eq!(built.clock(), Some(clock));

    let doc_id_2 = AssetId::new();
    let mut mutated = built;
    mutated.set_document_id_handle(Handle::new(doc_id_2));
    mutated.set_mode(RenderMode::ScreenSpaceCamera);
    mutated.set_frame_mode(CanvasFrameMode::Window);
    mutated.set_scale_mode(CanvasScaleMode::ConstantPhysicalSize);
    mutated.set_target_window(window_id_from_raw(5));
    mutated.set_sort_layer(SortLayer::new(7));
    mutated.set_sort_order(SortOrder::new(9));
    mutated.set_target_camera(None);
    mutated.set_world_placement(None);
    mutated.set_reference_resolution(Vector2::new(800.0, 600.0));
    mutated.set_screen_match_mode(CanvasScreenMatchMode::Shrink);
    mutated.set_match_width_or_height(0.75);
    mutated.set_pixels_per_unit(50.0);
    mutated.set_world_size(Vector2::new(4.0, 5.0));
    mutated.set_depth_test(true);
    mutated.set_face_camera(false);
    mutated.set_clock(None);

    assert_eq!(mutated.document_id().id(), doc_id_2);
    assert_eq!(mutated.mode(), RenderMode::ScreenSpaceCamera);
    assert_eq!(mutated.frame_mode(), CanvasFrameMode::Window);
    assert_eq!(mutated.scale_mode(), CanvasScaleMode::ConstantPhysicalSize);
    assert_eq!(mutated.target_window(), window_id_from_raw(5));
    assert_eq!(mutated.sort_layer(), SortLayer::new(7));
    assert_eq!(mutated.sort_order(), SortOrder::new(9));
    assert_eq!(mutated.target_camera(), None);
    assert_eq!(mutated.world_placement(), None);
    assert_eq!(mutated.reference_resolution(), Vector2::new(800.0, 600.0));
    assert_eq!(mutated.screen_match_mode(), CanvasScreenMatchMode::Shrink);
    assert_eq!(mutated.match_width_or_height(), 0.75);
    assert_eq!(mutated.pixels_per_unit(), 50.0);
    assert_eq!(mutated.world_size(), Vector2::new(4.0, 5.0));
    assert!(mutated.depth_test());
    assert!(!mutated.face_camera());
    assert_eq!(mutated.clock(), None);
}

#[test]
fn ui_canvas_mount_new_and_accessors() {
    let host = Entity::new(4, 1);
    let element = Entity::new(9, 2);
    let mount = UICanvasMount::new(host, element);
    assert_eq!(mount.host(), host);
    assert_eq!(mount.element(), element);
}

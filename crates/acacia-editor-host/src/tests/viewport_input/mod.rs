use super::*;
mod play;
mod tools;

#[test]
fn tools_and_gizmo_drawers_share_viewport_lines() {
    let mut renderer = crate::viewport_contract::ViewportRenderer::new(1, 1);
    let lines = crate::render_coordinator::gizmos::GizmoFrame::default().lines;
    renderer.set_extension_gizmos(lines.clone());
    renderer.set_tool_lines(lines);
}

#[test]
fn physical_controls_track_chords_and_release_without_generating_text() {
    let mut input = ViewportInput::default();
    assert_eq!(input.game_control("LeftCtrl", true), vec!["LeftCtrl"]);
    assert_eq!(input.game_control("W", true), vec!["LeftCtrl", "W"]);
    assert_eq!(input.game_control("W", true), vec!["LeftCtrl", "W"]);
    assert_eq!(input.game_control("LeftCtrl", false), vec!["W"]);
    assert_eq!(input.release_game_input(), Some([0.0, 0.0]));
    assert!(input.game_control("W", false).is_empty());
    assert_eq!(input.release_game_input(), None);
}

#[test]
fn cancelled_camera_drag_does_not_retain_fly_keys_for_the_next_drag() {
    let mut input = ViewportInput::default();
    input.begin_camera_drag("right", false);
    input.key("w", true);
    assert_ne!(input.fly_dir(), Vec3::ZERO);
    assert!(input.cancel_drag().is_none());
    input.begin_camera_drag("right", false);
    assert_eq!(input.fly_dir(), Vec3::ZERO);
    assert_eq!(input.camera_motion(50.0, 80.0), None);
}

#[test]
fn inactive_game_events_do_not_latch_controls_for_later_play() {
    let mut input = ViewportInput::default();
    let mut session =
        crate::test_play_backend::session(crate::test_play_backend::Backend::default());
    input.forward_game_key(&mut session, "w", true);
    input.forward_game_pointer(&mut session, [2.0, 4.0], Some(("left", "down")));
    assert_eq!(input.release_game_input(), None);
}

#[test]
fn fly_keys_and_tool_shortcuts_follow_the_camera_drag_mode() {
    let mut input = ViewportInput::default();
    assert_eq!(
        input.key("w", true),
        ViewportKeyAction::Tool(BuiltinTool::Move)
    );
    assert_eq!(input.fly_dir(), Vec3::ZERO);
    input.begin_camera_drag("right", false);
    assert_eq!(input.key("E", true), ViewportKeyAction::None);
    assert_eq!(input.fly_dir(), Vec3::new(0.0, 1.0, -1.0));
    input.key("w", false);
    assert_eq!(input.fly_dir(), Vec3::Y);
    input.end_drag();
    assert_eq!(input.fly_dir(), Vec3::ZERO);
    assert_eq!(input.key("F", true), ViewportKeyAction::Frame);
    assert_eq!(input.key("f", false), ViewportKeyAction::None);
}

#[test]
fn camera_motion_seeds_each_drag_and_gizmo_commit_retains_its_original_target() {
    let mut input = ViewportInput::default();
    input.begin_camera_drag("left", true);
    assert_eq!(input.camera_motion(100.0, 50.0), None);
    assert_eq!(
        input.camera_motion(106.0, 54.0),
        Some((DragMode::Orbit, 6.0, 4.0))
    );
    input.end_drag();
    input.begin_camera_drag("middle", false);
    assert_eq!(input.camera_motion(900.0, 700.0), None);
    let transform = TransformValues {
        position: [1.0, 2.0, 3.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
    };
    input.begin_gizmo_drag(Some(("original-node".into(), transform)), (2.0, 3.0));
    assert_eq!(input.camera_motion(20.0, 30.0), None);
    assert_eq!(input.end_drag(), Some(("original-node".into(), transform)));
    assert_eq!(input.end_drag(), None);
}

#[test]
fn game_input_tracks_controls_independently_from_editor_navigation() {
    let mut input = ViewportInput::default();
    input.begin_camera_drag("right", false);
    let update = input.game_key("w", true);
    assert_eq!(update.text.as_deref(), Some("w"));
    assert_eq!(update.keys, Some(vec!["W".to_string()]));
    assert_eq!(input.fly_dir(), Vec3::ZERO);
    input.game_key("Return", true);
    let update = input.game_key("w", false);
    assert!(update.text.is_none());
    assert_eq!(update.keys, Some(vec!["Enter".to_string()]));
    let update = input.game_key("Hello", true);
    assert_eq!(update.text.as_deref(), Some("Hello"));
    assert!(update.keys.is_none());
    input.game_pointer("left", "down");
    assert_eq!(input.play_buttons(), &["LeftButton".to_string()]);
    assert!(input.game_pointer("left", "cancel").is_empty());
}

#[test]
fn game_focus_loss_releases_both_device_states_once() {
    let mut input = ViewportInput::default();
    input.set_game_position(24.0, 36.0);
    input.game_key("w", true);
    input.game_pointer("left", "down");
    assert_eq!(input.release_game_input(), Some([24.0, 36.0]));
    assert!(input.play_buttons().is_empty());
    assert_eq!(input.game_key("s", true).keys, Some(vec!["S".to_string()]));
    assert_eq!(input.release_game_input(), Some([24.0, 36.0]));
    assert_eq!(input.release_game_input(), None);
}

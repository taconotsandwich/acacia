use super::*;
mod play;

#[test]
fn fly_keys_and_tool_shortcuts_follow_the_camera_drag_mode() {
    let mut input = ViewportInput::default();
    assert_eq!(
        input.key("w", true),
        ViewportKeyAction::Tool(EditorTool::Move)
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

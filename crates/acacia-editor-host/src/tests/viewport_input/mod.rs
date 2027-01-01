use super::*;
use acacia_core::engine::ToGlam;
mod anchor;
mod box_select;
mod extension;
mod games;
mod handles;
mod light_handles;
mod play;
mod tools;

#[test]
fn physical_controls_track_chords_and_release_without_generating_text() {
    let mut input = ViewportInput::default();
    assert_eq!(input.game_control("ControlLeft", true), vec!["ControlLeft"]);
    assert_eq!(input.game_control("KeyW", true), vec!["ControlLeft", "KeyW"]);
    assert_eq!(input.game_control("KeyW", true), vec!["ControlLeft", "KeyW"]);
    assert_eq!(input.game_control("ControlLeft", false), vec!["KeyW"]);
    assert_eq!(input.release_game_input(), Some([0.0, 0.0]));
    assert!(input.game_control("KeyW", false).is_empty());
    assert_eq!(input.release_game_input(), None);
}

#[test]
fn cancelled_camera_drag_does_not_retain_fly_keys_for_the_next_drag() {
    let mut input = ViewportInput::default();
    input.begin_camera_drag("right", false);
    input.key("KeyW", true);
    assert_ne!(input.fly_dir(), Vec3::ZERO);
    assert!(input.cancel_drag().is_none());
    input.begin_camera_drag("right", false);
    assert_eq!(input.fly_dir(), Vec3::ZERO);
    assert_eq!(input.camera_motion(50.0, 80.0), None);
}

#[test]
fn inactive_game_pointer_does_not_latch_controls_for_later_play() {
    let mut input = ViewportInput::default();
    let mut session = acacia_editor::test_play_backend::session(acacia_editor::test_play_backend::Backend::default());
    input.forward_game_pointer(&mut session, [2.0, 4.0], Some(("left", "down")));
    assert_eq!(input.release_game_input(), None);
}

#[test]
fn fly_keys_and_tool_shortcuts_follow_the_camera_drag_mode() {
    let mut input = ViewportInput::default();
    assert_eq!(input.key("KeyW", true), ViewportKeyAction::Tool(BuiltinTool::Move));
    assert_eq!(input.fly_dir(), Vec3::ZERO);
    input.begin_camera_drag("right", false);
    assert_eq!(input.key("KeyE", true), ViewportKeyAction::None);
    assert_eq!(input.fly_dir(), Vec3::new(0.0, 1.0, -1.0));
    input.key("KeyW", false);
    assert_eq!(input.fly_dir(), Vec3::Y);
    input.end_drag();
    assert_eq!(input.fly_dir(), Vec3::ZERO);
    assert_eq!(input.key("KeyF", true), ViewportKeyAction::Frame);
    assert_eq!(input.key("KeyF", false), ViewportKeyAction::None);
}

#[test]
fn camera_motion_seeds_each_drag_and_gizmo_commit_retains_its_original_target() {
    let mut input = ViewportInput::default();
    input.begin_camera_drag("left", true);
    assert_eq!(input.camera_motion(100.0, 50.0), None);
    assert_eq!(input.camera_motion(106.0, 54.0), Some((DragMode::Orbit, 6.0, 4.0)));
    input.end_drag();
    input.begin_camera_drag("middle", false);
    assert_eq!(input.camera_motion(900.0, 700.0), None);
    let transform = NodePose3D::new(Vector3::new(1.0, 2.0, 3.0), Quaternion::IDENTITY, Vector3::ONE);
    input.begin_gizmo_drag(Some(("original-node".into(), transform)), (2.0, 3.0));
    assert_eq!(input.camera_motion(20.0, 30.0), None);
    assert_eq!(input.end_drag(), Some(("original-node".into(), transform)));
    assert_eq!(input.end_drag(), None);
}

#[test]
fn game_input_tracks_controls_independently_from_editor_navigation() {
    let mut input = ViewportInput::default();
    input.begin_camera_drag("right", false);
    assert_eq!(input.game_control("KeyW", true), vec!["KeyW"]);
    assert_eq!(input.fly_dir(), Vec3::ZERO);
    input.game_control("Enter", true);
    assert_eq!(input.game_control("KeyW", false), vec!["Enter"]);
    input.game_pointer("left", "down");
    assert_eq!(input.play_buttons, ["LeftButton"]);
    assert!(input.game_pointer("left", "cancel").is_empty());
}

#[test]
fn game_focus_loss_releases_both_device_states_once() {
    let mut input = ViewportInput::default();
    input.set_game_position(24.0, 36.0);
    input.game_control("KeyW", true);
    input.game_pointer("left", "down");
    assert_eq!(input.release_game_input(), Some([24.0, 36.0]));
    assert!(input.play_buttons.is_empty());
    assert_eq!(input.game_control("KeyS", true), vec!["KeyS"]);
    assert_eq!(input.release_game_input(), Some([24.0, 36.0]));
    assert_eq!(input.release_game_input(), None);
}

#[test]
fn a_click_on_an_orientation_disc_aligns_the_view_and_a_drag_orbits_it() {
    let mut input = ViewportInput::default();
    input.begin_orientation_press(OrientationHit::Axis(ViewAxis::PosX), (100.0, 50.0));
    assert_eq!(input.drag_mode(), Some(DragMode::Orbit));
    assert_eq!(input.camera_motion(102.0, 51.0), Some((DragMode::Orbit, 2.0, 1.0)));
    assert_eq!(input.orientation_click((102.0, 51.0)), Some(ViewAxis::PosX));
    assert_eq!(input.end_drag(), None);

    input.begin_orientation_press(OrientationHit::Axis(ViewAxis::NegY), (100.0, 50.0));
    assert_eq!(
        input.camera_motion(100.0 + CLICK_SLOP + 1.0, 50.0),
        Some((DragMode::Orbit, CLICK_SLOP + 1.0, 0.0))
    );
    assert_eq!(input.orientation_click((100.0 + CLICK_SLOP + 1.0, 50.0)), None);
    input.end_drag();

    input.begin_orientation_press(OrientationHit::Widget, (100.0, 50.0));
    assert_eq!(input.orientation_click((100.0, 50.0)), None);
    input.begin_orientation_press(OrientationHit::Axis(ViewAxis::PosZ), (100.0, 50.0));
    input.cancel_drag();
    assert_eq!(
        input.orientation_click((100.0, 50.0)),
        None,
        "a cancelled press clicks nothing"
    );
}

#[test]
fn view_axes_pair_with_their_opposites() {
    for (axis, opposite) in [
        (ViewAxis::PosX, ViewAxis::NegX),
        (ViewAxis::PosY, ViewAxis::NegY),
        (ViewAxis::PosZ, ViewAxis::NegZ),
    ] {
        assert_eq!(axis.opposite(), opposite);
        assert_eq!(opposite.opposite(), axis);
    }
}

#[test]
fn frame_selection_frames_origin_when_empty_and_reports_unframeable_general_node() {
    use std::rc::Rc;

    use acacia_editor::session::EditorSession;
    use acacia_editor::state::NodeDimension;

    use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
    use crate::test_support::world_view::TestWorldView;

    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    assert!(session.new_world(None).is_success());
    assert!(session.select_nodes(&[]).is_success());
    let viewport = TestWorldView::new(64, 64);
    let framed_origin = Rc::clone(&viewport.framed_origin);
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );

    frame_selection(&mut session, &render);
    assert_eq!(framed_origin.get(), 1);
    assert!(
        !session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Nothing to frame"))
    );

    let (created, general_id) = session.create_node_with_preset("General", &[], NodeDimension::General);
    assert!(created.is_success(), "{}", created.message);
    let general_id = general_id.expect("general node id");
    assert!(session.select_node(&general_id).is_success());
    render.test_views_mut().viewport.set_selection(&[general_id]);

    frame_selection(&mut session, &render);
    assert_eq!(framed_origin.get(), 1);
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Nothing to frame"))
    );
    render.shutdown();
}

#[test]
fn frame_selection_uses_component_editor_frame_bounds() {
    use acacia_core::Aabb3D;
    use acacia_editor::session::{
        ComponentEditorHook, ComponentEditorHooks, ComponentEditorOutcome, ComponentEditorTarget, EditorSession,
    };
    use acacia_editor::state::{EditorState, Node, NodeDimension, ScriptBehaviorEntry};

    use std::rc::Rc;

    use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
    use crate::test_support::world_view::TestWorldView;

    #[derive(Debug)]
    struct BoundsHook(Aabb3D);

    impl ComponentEditorHooks for BoundsHook {
        fn run(
            &mut self,
            hook: ComponentEditorHook<'_>,
            _target: &ComponentEditorTarget<'_>,
        ) -> Result<ComponentEditorOutcome, acacia_editor::session::ComponentEditorHookError> {
            let frame_bounds = matches!(hook, ComponentEditorHook::FrameBounds).then_some(self.0);
            Ok(ComponentEditorOutcome {
                edits: Vec::new(),
                refusal: None,
                frame_bounds,
            })
        }
    }

    crate::initialize_editor_registry();
    let behavior = ScriptBehaviorEntry::managed("Game.Turret", "Turret", 1, 0, NodeDimension::General).unwrap();
    let key = behavior.descriptor.key.as_str().to_string();
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(vec![behavior], None);
    state.set_nodes(vec![Node::new("general", "General")]);
    state.select_node("general");
    let mut session = EditorSession::from_state(state);
    assert!(session.attach_script_to_node("general", "Game.Turret").is_success());

    let bounds = Aabb3D::from_center_half_extents(Vector3::new(1.0, 2.0, 3.0), Vector3::new(4.0, 5.0, 6.0));
    session.replace_component_editors([(key, false)], Some(Box::new(BoundsHook(bounds))));

    let mut viewport = TestWorldView::new(64, 64);
    viewport.frame_bounds_result = true;
    let framed_bounds = Rc::clone(&viewport.framed_bounds);
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    render.set_viewport_selection(&["general".to_string()]);

    frame_selection(&mut session, &render);

    assert_eq!(
        framed_bounds.get(),
        Some((bounds.center().to_glam(), bounds.half_extents().to_glam()))
    );
    assert!(
        !session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Nothing to frame"))
    );
    render.shutdown();
}

use acacia_app::Time;
use acacia_editor_play::{PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::test_support::{two_root_world, write_test_manifest};
use acacia_input::Input;
use acacia_input::engine::InputState;

#[test]
fn normal_play_input_uses_the_current_frame_delta() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-input"], "");
    let world = two_root_world();
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    let mut previous_input_time = 0.0;
    for _ in 0..3 {
        backend.step(1).unwrap();
        let world = backend.play_session().unwrap().world();
        let input_time = InputState::of(&world.resource::<Input>()).time;
        let delta = f64::from(world.resource::<Time>().delta_secs());
        assert_eq!(input_time, previous_input_time + delta);
        previous_input_time = input_time;
    }
    backend.exit().unwrap();
}

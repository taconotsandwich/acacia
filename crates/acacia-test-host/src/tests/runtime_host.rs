use super::*;
use acacia_ecs::{Phase, ResMut, Resource};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Ticks(u64);
impl Resource for Ticks {}

fn clock(frame: f32, fixed: f32) -> ControlledClock {
    ControlledClock {
        frame_delta_secs: frame,
        fixed_delta_secs: Some(fixed),
    }
}

#[test]
fn host_reports_actual_zero_and_multiple_fixed_ticks() {
    for (frame, fixed, expected) in [(0.01, 0.025, [0, 0, 1]), (0.025, 0.01, [2, 5, 7])] {
        let mut app = App::new();
        app.add_plugins(acacia_app::DefaultPlugins);
        app.add_resource(Ticks::default());
        app.add_system(Phase::FixedUpdate, |mut ticks: ResMut<Ticks>| ticks.0 += 1);
        let mut host =
            ApplicationHost::new(app, clock(frame, fixed), TestPresentation::Headless).unwrap();
        for (index, fixed) in expected.into_iter().enumerate() {
            host.step().unwrap();
            assert_eq!(host.clock(), (index as u64 + 1, fixed));
            assert_eq!(
                host.app.as_ref().unwrap().world.resource::<Ticks>().0,
                fixed
            );
        }
    }
}

#[test]
fn guarded_gameplay_failure_still_runs_shutdown_once() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let captured = calls.clone();
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    app.add_system(Phase::Update, || panic!("authored update failed"));
    app.add_shutdown_hook("authored cleanup", move |world| {
        captured
            .lock()
            .unwrap()
            .push(world.resource::<Time>().frame_count());
        Ok(())
    });
    let mut host =
        ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Headless).unwrap();
    assert!(host.step().unwrap_err().contains("authored update failed"));
    host.shutdown().unwrap();
    assert!(!host.is_active());
    drop(host);
    assert_eq!(*calls.lock().unwrap(), [1]);
}

#[test]
fn rejected_presentation_releases_the_owned_application() {
    let calls = Arc::new(Mutex::new(0));
    let captured = calls.clone();
    let mut app = App::new();
    app.add_shutdown_hook("cleanup", move |_| {
        *captured.lock().unwrap() += 1;
        Ok(())
    });
    let error = ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Windowed)
        .err()
        .unwrap();
    assert_eq!(error.kind, acacia_test::FailureKind::Capability);
    assert_eq!(*calls.lock().unwrap(), 1);
}

#[test]
fn headless_capture_reports_capability_without_stepping() {
    let mut host =
        ApplicationHost::new(App::new(), clock(0.01, 0.01), TestPresentation::Headless).unwrap();
    assert_eq!(
        pollster::block_on(host.capture_frame()).unwrap_err().kind,
        acacia_test::FailureKind::Capability
    );
    assert_eq!(host.clock(), (0, 0));
}

#[cfg(feature = "input")]
#[test]
fn commands_reach_normal_gameplay_polling_with_edges_and_held_state() {
    use acacia_input::{ControlId, InputResource};
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    app.add_plugin(acacia_input::InputPlugin);
    let samples = Arc::new(Mutex::new(Vec::new()));
    let captured = samples.clone();
    app.add_system(
        Phase::Update,
        move |input: acacia_ecs::Res<InputResource>| {
            let id = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
            captured.lock().unwrap().push((
                input.raw_state.keyboard.is_down(id),
                input.raw_state.keyboard.is_held(id),
                input.raw_state.keyboard.is_up(id),
                input.raw_state.keyboard.text_this_frame().to_owned(),
            ));
        },
    );
    let mut host =
        ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Headless).unwrap();
    host.queue_input(&TestCommand::Press {
        key: "Space".into(),
    })
    .unwrap();
    host.queue_input(&TestCommand::TypeText {
        text: "hello".into(),
    })
    .unwrap();
    host.step().unwrap();
    host.step().unwrap();
    host.queue_input(&TestCommand::ReleaseAll).unwrap();
    host.step().unwrap();
    assert_eq!(
        *samples.lock().unwrap(),
        [
            (true, true, false, "hello".into()),
            (false, true, false, "".into()),
            (false, false, true, "".into())
        ]
    );
}

#[test]
fn rejected_start_preserves_shutdown_failure() {
    let mut app = App::new();
    app.add_shutdown_hook("cleanup", |_| Err("cleanup failed".into()));
    let error = ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Windowed)
        .err()
        .unwrap();
    assert_eq!(error.kind, acacia_test::FailureKind::Teardown);
    assert!(error.message.contains("headless or offscreen"));
    assert!(error.message.contains("cleanup failed"));
}

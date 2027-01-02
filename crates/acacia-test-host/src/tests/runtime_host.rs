use super::*;
#[cfg(all(feature = "window", feature = "input"))]
use acacia_core::engine::window_id_from_raw;
use acacia_ecs::{Phase, ResMut, Resource};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Ticks(u64);
impl Resource for Ticks {}

fn clock(frame: f32, fixed: f32) -> ControlledClock {
    ControlledClock {
        frame_delta: frame,
        fixed_delta: Some(fixed),
    }
}

#[test]
fn host_reports_actual_zero_and_multiple_fixed_ticks() {
    for (frame, fixed, expected) in [(0.01, 0.025, [0, 0, 1]), (0.025, 0.01, [2, 5, 7])] {
        let mut app = App::new();
        app.add_plugins(acacia_app::DefaultPlugins);
        app.add_resource(Ticks::default());
        app.add_system(Phase::FixedUpdate, |mut ticks: ResMut<Ticks>| ticks.0 += 1);
        let mut host = ApplicationHost::new(app, clock(frame, fixed), TestPresentation::Headless).unwrap();
        for (index, fixed) in expected.into_iter().enumerate() {
            host.step().unwrap();
            assert_eq!(host.clock(), (index as u64 + 1, fixed));
            assert_eq!(host.app.as_ref().unwrap().world.resource::<Ticks>().0, fixed);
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
        captured.lock().unwrap().push(world.resource::<Time>().frame_count());
        Ok(())
    });
    let mut host = ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Headless).unwrap();
    assert!(matches!(
        host.step(),
        Err(HostError::Step(ref panic)) if panic.message.contains("authored update failed")
    ));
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
    let mut host = ApplicationHost::new(App::new(), clock(0.01, 0.01), TestPresentation::Headless).unwrap();
    assert_eq!(
        pollster::block_on(host.capture_frame()).unwrap_err().kind,
        acacia_test::FailureKind::Capability
    );
    assert_eq!(host.clock(), (0, 0));
}

#[cfg(feature = "input")]
#[test]
fn commands_reach_normal_gameplay_polling_with_edges_and_held_state() {
    use acacia_input::{ControlId, Input, engine::InputState};
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    app.add_plugin(acacia_input::InputPlugin);
    // Typed text reaches gameplay while a text session holds text input.
    InputState::of_mut(&mut app.world.resource_mut::<Input>()).set_text_input_claimed(true);
    let samples = Arc::new(Mutex::new(Vec::new()));
    let captured = samples.clone();
    app.add_system(Phase::Update, move |input: acacia_ecs::Res<Input>| {
        let input = InputState::of(&input);
        let id = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
        captured.lock().unwrap().push((
            input.raw_state.keyboard.is_down(id),
            input.raw_state.keyboard.is_held(id),
            input.raw_state.keyboard.is_up(id),
            input.raw_state.keyboard.text_this_frame().to_owned(),
        ));
    });
    let mut host = ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Headless).unwrap();
    host.queue_input(&TestCommand::Press {
        window: 0,
        key: "Space".into(),
    })
    .unwrap();
    host.queue_input(&TestCommand::TypeText {
        window: 0,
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

#[cfg(all(feature = "window", feature = "input"))]
#[test]
fn authored_window_commands_and_deferred_close_share_the_application_lifecycle() {
    use acacia_test::WindowTestAction;
    use acacia_window::*;
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    app.add_plugin(acacia_input::InputPlugin);
    let descriptor = WindowDescriptor {
        title: "Panel".into(),
        size: acacia_window::WindowSize::new(800, 600),
        ..Default::default()
    };
    let mut commands = WindowCommands::default();
    commands.create_for(window_id_from_raw(4), descriptor);
    app.add_resource(commands);
    let mut close = WindowCloseRequests::default();
    close.defer(window_id_from_raw(4));
    app.add_resource(close);
    let mut host = ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Headless).unwrap();
    let action = |host: &mut ApplicationHost, action| {
        host.queue_input(&TestCommand::Window {
            window: "Panel".into(),
            action,
            source: None,
        })
        .unwrap()
    };
    action(&mut host, WindowTestAction::ExpectOpen { value: true });
    action(
        &mut host,
        WindowTestAction::Resize {
            width: 300,
            height: 200,
        },
    );
    host.step().unwrap();
    {
        let windows = host.app.as_mut().unwrap().world.resource::<Windows>();
        let panel = windows.get(window_id_from_raw(4)).unwrap();
        assert_eq!((panel.width, panel.height), (300, 200));
        assert!(!panel.close_requested);
    }
    action(&mut host, WindowTestAction::Close);
    action(&mut host, WindowTestAction::ExpectOpen { value: true });
    assert!(
        host.app
            .as_mut()
            .unwrap()
            .world
            .resource_mut::<WindowCloseRequests>()
            .take(window_id_from_raw(4))
    );
    host.step().unwrap();
    action(&mut host, WindowTestAction::ExpectOpen { value: true });
    host.app
        .as_mut()
        .unwrap()
        .world
        .resource_mut::<WindowCommands>()
        .request_close_for(window_id_from_raw(4));
    host.step().unwrap();
    action(&mut host, WindowTestAction::ExpectOpen { value: false });
    assert!(
        host.queue_input(&TestCommand::Press {
            window: 4,
            key: "Space".into()
        })
        .unwrap_err()
        .message
        .contains("not open")
    );
    host.queue_input(&TestCommand::Window {
        window: acacia_core::WindowId::PRIMARY.into(),
        action: WindowTestAction::Close,
        source: None,
    })
    .unwrap();
    assert!(
        host.app
            .as_mut()
            .unwrap()
            .world
            .resource::<acacia_app::AppExit>()
            .is_requested()
    );
}

#[test]
fn world_exposes_live_application_until_shutdown() {
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    let mut host = ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Headless).unwrap();
    let world = host.world().expect("active host exposes its application world");
    assert!(world.get_resource::<Time>().is_some());
    host.shutdown().unwrap();
    assert!(host.world().is_none());
}

#[test]
fn capture_logs_drains_world_console_logs_through_host_trait() {
    use acacia_console::{LogCollector, LogEntry, LogLevel, LogSource};

    let directory = tempfile::tempdir().unwrap();
    let mut evidence =
        crate::evidence::Evidence::new(directory.path().join("run"), directory.path(), "host-logs", false).unwrap();
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    evidence.install(&mut app);
    let (tx, rx) = LogCollector::channel();
    app.world
        .insert_resource(acacia_app::console_plugin::LogReceiverResource(rx));
    let mut host = ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Headless).unwrap();

    tx.send(LogEntry {
        id: 0,
        timestamp_ms: 0.0,
        frame_number: None,
        level: LogLevel::Log,
        category: "Test".into(),
        message: "captured via host trait".into(),
        source: LogSource::Engine,
        stack_trace: None,
        context_entity: None,
    });
    Host::capture_logs(&mut host);
    evidence.collect();

    let logs = evidence.drain_logs();
    assert!(
        logs.iter().any(|entry| entry.message == "captured via host trait"),
        "expected host.capture_logs to drain console logs, got {logs:?}"
    );
}

#[cfg(feature = "window")]
#[test]
fn window_commands_update_window_state_fields_during_host_lifecycle() {
    use acacia_window::*;

    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    let mut commands = WindowCommands::default();
    commands.set_title("Renamed Window");
    commands.set_cursor_visible_for(PRIMARY_WINDOW_ID, false);
    app.add_resource(commands);

    let mut host = ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Headless).unwrap();
    {
        let primary = host.world().unwrap().resource::<WindowState>();
        assert_eq!(primary.title, "Renamed Window");
        assert!(!primary.cursor_visible);
    }

    host.app
        .as_mut()
        .unwrap()
        .world
        .resource_mut::<WindowCommands>()
        .set_title("Stepped Title");
    host.step().unwrap();
    assert_eq!(host.world().unwrap().resource::<WindowState>().title, "Stepped Title");
}

#[cfg(feature = "window")]
#[test]
fn a_window_reads_the_monitor_and_video_mode_the_host_was_asked_for() {
    use acacia_app::WindowMode;
    use acacia_window::*;

    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    app.add_resource(WindowCommands::default());
    let mut host = ApplicationHost::new(app, clock(0.01, 0.01), TestPresentation::Headless).unwrap();
    let id = PRIMARY_WINDOW_ID;
    let mode = VideoMode {
        width: 1280,
        height: 720,
        refresh_rate_millihertz: 60_000,
    };
    let send = |host: &mut ApplicationHost, command: WindowCommand| {
        let world = &mut host.app.as_mut().unwrap().world;
        world.resource_mut::<WindowCommands>().queue.push(command);
        host.step().unwrap();
        let state = host.world().unwrap().resource::<WindowState>();
        (state.monitor.clone(), state.fullscreen, state.video_mode)
    };

    let name = "DP-2".to_string();
    assert_eq!(
        send(&mut host, WindowCommand::SetMonitor { id, name }),
        (Some("DP-2".to_string()), WindowMode::Windowed, None)
    );
    assert_eq!(
        send(&mut host, WindowCommand::SetVideoMode { id, mode }),
        (Some("DP-2".to_string()), WindowMode::Exclusive, Some(mode))
    );
    let exclusive = WindowCommand::SetFullscreen {
        id,
        mode: WindowMode::Exclusive,
    };
    assert_eq!(
        send(&mut host, exclusive),
        (Some("DP-2".to_string()), WindowMode::Exclusive, Some(mode))
    );
    let borderless = WindowCommand::SetFullscreen {
        id,
        mode: WindowMode::Borderless,
    };
    assert_eq!(
        send(&mut host, borderless),
        (Some("DP-2".to_string()), WindowMode::Borderless, None)
    );
}

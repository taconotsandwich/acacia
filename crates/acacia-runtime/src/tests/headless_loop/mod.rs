use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use acacia_app::{MinimalPlugins, PluginGroup, ServerPlugins};
use acacia_ecs::{
    Phase, Resource,
    system::param::{Res, ResMut},
};

use super::*;

struct TickCount(u32);

impl Resource for TickCount {}

struct FrameCount(u32);

impl Resource for FrameCount {}

struct FakeClock {
    now: Duration,
    oversleeps: VecDeque<Duration>,
    sleep_calls: u32,
}

impl FakeClock {
    fn exact() -> Self {
        Self {
            now: Duration::ZERO,
            oversleeps: VecDeque::new(),
            sleep_calls: 0,
        }
    }

    fn with_oversleeps(oversleeps: impl IntoIterator<Item = Duration>) -> Self {
        Self {
            now: Duration::ZERO,
            oversleeps: oversleeps.into_iter().collect(),
            sleep_calls: 0,
        }
    }
}

impl LoopClock for FakeClock {
    fn now(&self) -> Duration {
        self.now
    }

    fn sleep(&mut self, duration: Duration) {
        self.sleep_calls += 1;
        self.now += duration + self.oversleeps.pop_front().unwrap_or_default();
    }
}

fn stop_after_three(mut count: ResMut<TickCount>, exit: Res<AppExit>) {
    count.0 += 1;
    if count.0 == 3 {
        exit.request();
    }
}

fn stop_if_fixed_update_stalls(mut count: ResMut<FrameCount>, exit: Res<AppExit>) {
    count.0 += 1;
    if count.0 == 5 {
        exit.request();
    }
}

#[cfg(feature = "acacia-http-server")]
#[test]
fn fatal_http_service_error_stops_the_loop() {
    let mut app = App::new();
    app.add_plugin(acacia_http_server::HttpPlugin::new());
    app.world.insert_resource(FixedTimestep::default());
    app.world
        .resource::<acacia_http_server::HttpServer>()
        .report_fatal_error("required HTTP bind failed");
    let timing = HeadlessLoopTiming {
        tick_delta: Duration::from_millis(16),
        fixed_delta_secs: 0.016,
        max_catch_up_ticks: 1,
    };

    let error = advance_tick(&mut app, timing).unwrap_err();
    assert!(matches!(
        error,
        HeadlessLoopError::HttpFatal(message) if message == "required HTTP bind failed"
    ));
}

#[test]
fn installs_default_fixed_timestep_and_runs_one_fixed_update_per_tick() {
    let mut app = App::new();
    MinimalPlugins.build(&mut app);
    app.add_resource(TickCount(0));
    app.add_system(Phase::FixedUpdate, stop_after_three);
    let mut clock = FakeClock::exact();

    let report = drive(&mut app, &mut clock).unwrap();

    assert_eq!(report.ticks, 3);
    assert_eq!(report.dropped_ticks, 0);
    assert_eq!(app.world.resource::<TickCount>().0, 3);
    assert_eq!(app.world.resource::<Time>().frame_count(), 3);
    let fixed = app.world.resource::<FixedTimestep>();
    assert_eq!(fixed.fixed_delta_secs, FixedTimestep::default().fixed_delta_secs);
    assert_eq!(fixed.max_iterations, FixedTimestep::default().max_iterations);
    assert!(fixed.accumulator.abs() < f32::EPSILON);
    assert_eq!(clock.sleep_calls, 2);
}

#[test]
fn non_round_tripping_rate_runs_exactly_one_fixed_update_per_tick() {
    let fixed_delta_secs = 1.0f32 / 144.0;
    assert!(Duration::from_secs_f32(fixed_delta_secs).as_secs_f32() < fixed_delta_secs);

    let mut app = App::new();
    ServerPlugins.build(&mut app);
    app.add_resource(FixedTimestep::with_fixed_delta(fixed_delta_secs));
    app.add_resource(TickCount(0));
    app.add_resource(FrameCount(0));
    app.add_system(Phase::FixedUpdate, stop_after_three);
    app.add_system(Phase::Update, stop_if_fixed_update_stalls);
    let mut clock = FakeClock::exact();

    let report = drive(&mut app, &mut clock).unwrap();

    assert_eq!(report.ticks, 3);
    assert_eq!(report.dropped_ticks, 0);
    assert_eq!(app.world.resource::<TickCount>().0, 3);
    assert_eq!(app.world.resource::<FrameCount>().0, 3);
    assert_eq!(app.world.resource::<Time>().delta_time(), fixed_delta_secs);
    assert_eq!(app.world.resource::<FixedTimestep>().delta_secs, fixed_delta_secs);
    assert_eq!(app.world.resource::<FixedTimestep>().accumulator, 0.0);
    assert_eq!(clock.sleep_calls, 2);
}

#[test]
fn configured_max_iterations_bounds_catch_up() {
    fn stop_after_four(mut count: ResMut<TickCount>, exit: Res<AppExit>) {
        count.0 += 1;
        if count.0 == 4 {
            exit.request();
        }
    }

    let mut app = App::new();
    MinimalPlugins.build(&mut app);
    let mut fixed = FixedTimestep::with_fixed_delta(0.01);
    fixed.max_iterations = 3;
    app.add_resource(fixed);
    app.add_resource(TickCount(0));
    app.add_system(Phase::FixedUpdate, stop_after_four);
    let mut clock = FakeClock::with_oversleeps([Duration::from_millis(90)]);

    let report = drive(&mut app, &mut clock).unwrap();

    assert_eq!(report.ticks, 4);
    assert_eq!(report.dropped_ticks, 7);
    assert_eq!(app.world.resource::<TickCount>().0, 4);
    assert_eq!(app.world.resource::<FixedTimestep>().max_iterations, 3);
    assert_eq!(clock.sleep_calls, 1);
}

#[test]
fn preserves_project_fixed_timestep_configuration() {
    let mut app = App::new();
    let mut fixed = FixedTimestep::with_fixed_delta(1.0 / 120.0);
    fixed.max_iterations = 3;
    app.add_resource(fixed);

    let (timing, _) = prepare_app(&mut app).unwrap();

    assert_eq!(
        timing,
        HeadlessLoopTiming {
            tick_delta: Duration::from_secs_f32(1.0 / 120.0),
            fixed_delta_secs: 1.0 / 120.0,
            max_catch_up_ticks: 3,
        }
    );
    let fixed = app.world.resource::<FixedTimestep>();
    assert_eq!(fixed.fixed_delta_secs, 1.0 / 120.0);
    assert_eq!(fixed.max_iterations, 3);
}

#[test]
fn process_runner_always_runs_shutdown_hooks_after_tick_failure() {
    fn panic_on_tick() {
        panic!("test tick panic");
    }

    let shutdown_calls = Arc::new(Mutex::new(0));
    let hook_calls = Arc::clone(&shutdown_calls);
    let mut app = App::new();
    app.add_system(Phase::Update, panic_on_tick);
    app.add_shutdown_hook("test-count", move |_| {
        *hook_calls.lock().unwrap() += 1;
        Ok(())
    });
    let mut clock = FakeClock::exact();

    let result = with_shutdown(app, |app| drive(app, &mut clock));

    assert!(matches!(result, Err(HeadlessLoopError::Tick(_))));
    assert_eq!(*shutdown_calls.lock().unwrap(), 1);
}

#[test]
fn process_runner_runs_shutdown_hooks_during_unwind() {
    let shutdown_calls = Arc::new(Mutex::new(0));
    let hook_calls = Arc::clone(&shutdown_calls);
    let mut app = App::new();
    app.add_shutdown_hook("test-count", move |_| {
        *hook_calls.lock().unwrap() += 1;
        Ok(())
    });

    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = with_shutdown::<()>(app, |_| panic!("loop operation failed"));
    }));

    assert!(unwind.is_err());
    assert_eq!(*shutdown_calls.lock().unwrap(), 1);
}

#[test]
fn process_runner_runs_shutdown_hooks_after_requested_stop() {
    fn stop(exit: Res<AppExit>) {
        exit.request_with_code(23);
    }

    let shutdown_calls = Arc::new(Mutex::new(0));
    let hook_calls = Arc::clone(&shutdown_calls);
    let mut app = App::new();
    app.add_system(Phase::Update, stop);
    app.add_shutdown_hook("test-count", move |_| {
        *hook_calls.lock().unwrap() += 1;
        Ok(())
    });
    let mut clock = FakeClock::exact();

    let result = with_shutdown(app, |app| drive(app, &mut clock));

    let report = result.unwrap();
    assert_eq!(report.ticks, 1);
    assert_eq!(report.exit_code, 23);
    assert_eq!(*shutdown_calls.lock().unwrap(), 1);
}

#[test]
fn process_runner_reports_shutdown_failure_after_successful_run() {
    let mut app = App::new();
    app.add_shutdown_hook("test-failure", |_| Err("shutdown rejected".into()));

    let error = with_shutdown(app, |_| Ok(())).unwrap_err();

    assert!(matches!(
        error,
        HeadlessLoopError::Shutdown(ref shutdown)
            if matches!(
                shutdown.failures(),
                [hook]
                    if hook.name() == "test-failure"
                        && hook.kind() == acacia_app::ShutdownHookFailureKind::Error
                        && hook.message() == "shutdown rejected"
            )
    ));
}

#[test]
fn process_runner_combines_run_and_shutdown_failures() {
    let mut app = App::new();
    app.add_shutdown_hook("test-failure", |_| Err("shutdown rejected".into()));

    let error = with_shutdown::<()>(app, |_| Err(HeadlessLoopError::FixedUpdateDisabled)).unwrap_err();

    match error {
        HeadlessLoopError::RunAndShutdown { run, shutdown } => {
            assert!(matches!(*run, HeadlessLoopError::FixedUpdateDisabled));
            assert!(matches!(
                shutdown.failures(),
                [hook]
                    if hook.name() == "test-failure"
                        && hook.kind() == acacia_app::ShutdownHookFailureKind::Error
                        && hook.message() == "shutdown rejected"
            ));
        }
        other => panic!("expected combined run/shutdown failure, got {other}"),
    }
}

#[test]
fn rejects_invalid_fixed_timestep_configuration() {
    let mut app = App::new();
    app.add_resource(FixedTimestep::with_fixed_delta(f32::NAN));
    let error = prepare_app(&mut app).unwrap_err();
    assert!(matches!(error, HeadlessLoopError::InvalidFixedTimestep { .. }));

    let mut app = App::new();
    let fixed = FixedTimestep {
        max_iterations: 0,
        ..Default::default()
    };
    app.add_resource(fixed);
    let error = prepare_app(&mut app).unwrap_err();
    assert!(matches!(error, HeadlessLoopError::FixedUpdateDisabled));
}

#[test]
fn rejects_failed_project_startup_before_the_first_tick() {
    let mut app = App::new();
    app.world
        .insert_resource(crate::StartupError::new("startup world is invalid"));

    let error = prepare_app(&mut app).unwrap_err();

    assert!(matches!(
        error,
        HeadlessLoopError::Startup(ref failure) if failure.summary().contains("startup world is invalid")
    ));
    assert!(std::error::Error::source(&error).is_some());
}

/// No platform tells a headless game anything, so what its screen reports
/// reaches the game through the loop: a script's clipboard task ends in the
/// tick after the request, and the reports do not pile up.
#[cfg(feature = "internal-window")]
#[test]
fn each_tick_reads_what_the_screen_reported_in_the_last_one() {
    use acacia_window::{PRIMARY_WINDOW_ID, WindowError, WindowEvents, engine::read_window_clipboard_text};

    let mut app = App::new();
    MinimalPlugins.build(&mut app);
    let screen = crate::offscreen_screen::headless_screen(&app.world);
    app.add_plugin(crate::OffscreenScreenPlugin(screen));
    let (timing, _) = prepare_app(&mut app).unwrap();
    advance_tick(&mut app, timing).unwrap();

    let task = read_window_clipboard_text(&mut app.world, PRIMARY_WINDOW_ID).expect("a headless game has a window");
    advance_tick(&mut app, timing).unwrap();
    assert!(!task.is_done(), "the request is taken at the end of its own tick");

    advance_tick(&mut app, timing).unwrap();
    assert!(app.world.resource::<WindowEvents>().queue.is_empty());
    assert_eq!(task.try_take().ok(), Some(Err(WindowError::ClipboardUnavailable)));
}

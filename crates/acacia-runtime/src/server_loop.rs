use std::fmt;
use std::time::{Duration, Instant};

use acacia_app::{App, AppExit, ShutdownFailure, TickPanic, Time};
use acacia_ecs::FixedTimestep;

#[derive(Clone, Copy, Debug, PartialEq)]
struct ServerLoopTiming {
    tick_delta: Duration,
    fixed_delta_secs: f32,
    max_catch_up_ticks: u32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ServerLoopReport {
    pub(crate) ticks: u64,
    pub(crate) dropped_ticks: u64,
    pub(crate) exit_code: i32,
}

#[derive(Debug)]
pub(crate) enum ServerLoopError {
    Startup(String),
    InvalidFixedTimestep {
        fixed_delta_secs: f32,
    },
    FixedUpdateDisabled,
    SignalHandler(ctrlc::Error),
    Tick(TickPanic),
    Shutdown(ShutdownFailure),
    RunAndShutdown {
        run: Box<ServerLoopError>,
        shutdown: ShutdownFailure,
    },
}

impl fmt::Display for ServerLoopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Startup(message) => write!(f, "dedicated-server startup failed: {message}"),
            Self::InvalidFixedTimestep { fixed_delta_secs } => write!(
                f,
                "fixed timestep must be finite and greater than zero, got {fixed_delta_secs}"
            ),
            Self::FixedUpdateDisabled => {
                write!(f, "fixed timestep max_iterations must be greater than zero")
            }
            Self::SignalHandler(err) => write!(f, "failed to install signal handler: {err}"),
            Self::Tick(err) => err.fmt(f),
            Self::Shutdown(err) => write!(f, "dedicated-server shutdown failed: {err}"),
            Self::RunAndShutdown { run, shutdown } => write!(
                f,
                "dedicated-server run failed: {run}; shutdown also failed: {shutdown}"
            ),
        }
    }
}

impl std::error::Error for ServerLoopError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SignalHandler(err) => Some(err),
            Self::Tick(err) => Some(err),
            Self::Shutdown(err) => Some(err),
            Self::RunAndShutdown { run, .. } => Some(run.as_ref()),
            _ => None,
        }
    }
}

trait ServerClock {
    fn now(&self) -> Duration;
    fn sleep(&mut self, duration: Duration);
}

struct SystemClock {
    started_at: Instant,
}

impl SystemClock {
    fn new() -> Self {
        Self {
            started_at: Instant::now(),
        }
    }
}

impl ServerClock for SystemClock {
    fn now(&self) -> Duration {
        self.started_at.elapsed()
    }

    fn sleep(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

pub(crate) fn run(app: App) -> Result<ServerLoopReport, ServerLoopError> {
    with_shutdown(app, |app| {
        let exit = ensure_exit_resource(app);
        install_process_signal_handler(exit).map_err(ServerLoopError::SignalHandler)?;
        let mut clock = SystemClock::new();
        drive(app, &mut clock)
    })
}

struct ServerAppOwner(Option<App>);

impl ServerAppOwner {
    fn new(app: App) -> Self {
        Self(Some(app))
    }

    fn app_mut(&mut self) -> &mut App {
        self.0.as_mut().expect("server app ownership was consumed")
    }

    fn shutdown(mut self) -> Result<(), ShutdownFailure> {
        let Some(mut app) = self.0.take() else {
            return Ok(());
        };
        app.shutdown()
    }
}

impl Drop for ServerAppOwner {
    fn drop(&mut self) {
        if let Some(mut app) = self.0.take() {
            if let Err(error) = app.shutdown() {
                tracing::error!("dedicated-server shutdown failed during drop: {error}");
            }
        }
    }
}

fn with_shutdown<R>(
    app: App,
    operation: impl FnOnce(&mut App) -> Result<R, ServerLoopError>,
) -> Result<R, ServerLoopError> {
    let mut owner = ServerAppOwner::new(app);
    let run = operation(owner.app_mut());
    let shutdown = owner.shutdown();
    match (run, shutdown) {
        (Ok(value), Ok(())) => Ok(value),
        (Ok(_), Err(shutdown)) => Err(ServerLoopError::Shutdown(shutdown)),
        (Err(run), Ok(())) => Err(run),
        (Err(run), Err(shutdown)) => Err(ServerLoopError::RunAndShutdown {
            run: Box::new(run),
            shutdown,
        }),
    }
}

fn drive<C>(app: &mut App, clock: &mut C) -> Result<ServerLoopReport, ServerLoopError>
where
    C: ServerClock,
{
    let (timing, exit) = prepare_app(app)?;
    let mut report = ServerLoopReport::default();
    let mut next_tick = clock.now();

    loop {
        if exit.is_requested() {
            break;
        }

        let now = clock.now();
        if now < next_tick {
            clock.sleep(next_tick - now);
            continue;
        }

        let due_ticks = ticks_due(now - next_tick, timing.tick_delta);
        let ticks_to_run = due_ticks.min(u64::from(timing.max_catch_up_ticks));
        let overloaded = due_ticks > ticks_to_run;
        report.dropped_ticks = report
            .dropped_ticks
            .saturating_add(due_ticks.saturating_sub(ticks_to_run));

        for _ in 0..ticks_to_run {
            if exit.is_requested() {
                break;
            }

            advance_tick(app, timing)?;
            report.ticks = report.ticks.saturating_add(1);
            next_tick += timing.tick_delta;
        }

        if overloaded && !exit.is_requested() {
            next_tick = clock.now() + timing.tick_delta;
        }
    }

    report.exit_code = exit.exit_code().unwrap_or(0);
    Ok(report)
}

fn prepare_app(app: &mut App) -> Result<(ServerLoopTiming, AppExit), ServerLoopError> {
    if let Some(failure) = app.world.get_resource::<acacia_runtime::StartupFailure>() {
        return Err(ServerLoopError::Startup(failure.summary()));
    }

    if app.world.get_resource::<FixedTimestep>().is_none() {
        app.world.insert_resource(FixedTimestep::default());
    }

    let fixed = app.world.resource_mut::<FixedTimestep>();
    if !fixed.fixed_delta_secs.is_finite() || fixed.fixed_delta_secs <= 0.0 {
        return Err(ServerLoopError::InvalidFixedTimestep {
            fixed_delta_secs: fixed.fixed_delta_secs,
        });
    }
    if fixed.max_iterations == 0 {
        return Err(ServerLoopError::FixedUpdateDisabled);
    }

    let timing = ServerLoopTiming {
        tick_delta: Duration::from_secs_f32(fixed.fixed_delta_secs),
        fixed_delta_secs: fixed.fixed_delta_secs,
        max_catch_up_ticks: fixed.max_iterations,
    };
    if timing.tick_delta.is_zero() {
        return Err(ServerLoopError::InvalidFixedTimestep {
            fixed_delta_secs: fixed.fixed_delta_secs,
        });
    }

    fixed.accumulator = 0.0;
    fixed.delta_secs = 0.0;
    fixed.in_fixed_update = false;

    let exit = ensure_exit_resource(app);

    Ok((timing, exit))
}

fn ensure_exit_resource(app: &mut App) -> AppExit {
    match app.world.get_resource::<AppExit>() {
        Some(exit) => exit.clone(),
        None => {
            let exit = AppExit::default();
            app.world.insert_resource(exit.clone());
            exit
        }
    }
}

fn advance_tick(app: &mut App, timing: ServerLoopTiming) -> Result<(), ServerLoopError> {
    if let Some(time) = app.world.get_resource_mut::<Time>() {
        time.advance_seconds_before_schedule(timing.fixed_delta_secs);
    }
    app.world.resource_mut::<FixedTimestep>().delta_secs = timing.fixed_delta_secs;
    app.update_guarded().map_err(ServerLoopError::Tick)?;
    #[cfg(feature = "internal-server-http")]
    if let Some(error) = app
        .world
        .get_resource::<acacia_http::HttpServer>()
        .and_then(acacia_http::HttpServer::fatal_error)
    {
        return Err(ServerLoopError::Startup(error));
    }
    Ok(())
}

fn ticks_due(overdue: Duration, tick_delta: Duration) -> u64 {
    let ticks = overdue.as_nanos() / tick_delta.as_nanos();
    ticks.saturating_add(1).min(u128::from(u64::MAX)) as u64
}

fn install_process_signal_handler(exit: AppExit) -> Result<(), ctrlc::Error> {
    ctrlc::set_handler(move || exit.request())
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use acacia_app::{MinimalPlugins, PluginGroup, ServerPlugins};
    use acacia_ecs::{
        system::param::{Res, ResMut},
        Phase, Resource,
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

    impl ServerClock for FakeClock {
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

    #[cfg(feature = "internal-server-http")]
    #[test]
    fn fatal_http_service_error_stops_the_dedicated_server_loop() {
        let mut app = App::new();
        app.add_plugin(acacia_http::HttpPlugin::new());
        app.world.insert_resource(FixedTimestep::default());
        app.world
            .resource::<acacia_http::HttpServer>()
            .report_fatal_error("required HTTP bind failed");
        let timing = ServerLoopTiming {
            tick_delta: Duration::from_millis(16),
            fixed_delta_secs: 0.016,
            max_catch_up_ticks: 1,
        };

        let error = advance_tick(&mut app, timing).unwrap_err();
        assert!(matches!(
            error,
            ServerLoopError::Startup(message) if message == "required HTTP bind failed"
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
        assert_eq!(
            fixed.fixed_delta_secs,
            FixedTimestep::default().fixed_delta_secs
        );
        assert_eq!(
            fixed.max_iterations,
            FixedTimestep::default().max_iterations
        );
        assert!(fixed.accumulator.abs() < f32::EPSILON);
        assert_eq!(clock.sleep_calls, 2);
    }

    #[test]
    fn non_round_tripping_rate_runs_exactly_one_fixed_update_per_server_tick() {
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
        assert_eq!(app.world.resource::<Time>().delta_secs(), fixed_delta_secs);
        assert_eq!(
            app.world.resource::<FixedTimestep>().delta_secs,
            fixed_delta_secs
        );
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
            ServerLoopTiming {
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

        assert!(matches!(result, Err(ServerLoopError::Tick(_))));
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
            let _ = with_shutdown::<()>(app, |_| panic!("server operation failed"));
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
        app.add_shutdown_hook("test-failure", |_| Err("shutdown rejected".to_string()));

        let error = with_shutdown(app, |_| Ok(())).unwrap_err();

        assert!(matches!(&error, ServerLoopError::Shutdown(_)));
        assert!(error.to_string().contains("shutdown rejected"));
    }

    #[test]
    fn process_runner_combines_run_and_shutdown_failures() {
        let mut app = App::new();
        app.add_shutdown_hook("test-failure", |_| Err("shutdown rejected".to_string()));

        let error =
            with_shutdown::<()>(app, |_| Err(ServerLoopError::FixedUpdateDisabled)).unwrap_err();

        match error {
            ServerLoopError::RunAndShutdown { run, shutdown } => {
                assert!(matches!(*run, ServerLoopError::FixedUpdateDisabled));
                assert!(shutdown.to_string().contains("shutdown rejected"));
            }
            other => panic!("expected combined run/shutdown failure, got {other}"),
        }
    }

    #[test]
    fn rejects_invalid_fixed_timestep_configuration() {
        let mut app = App::new();
        app.add_resource(FixedTimestep::with_fixed_delta(f32::NAN));
        let error = prepare_app(&mut app).unwrap_err();
        assert!(matches!(
            error,
            ServerLoopError::InvalidFixedTimestep { .. }
        ));

        let mut app = App::new();
        let fixed = FixedTimestep {
            max_iterations: 0,
            ..Default::default()
        };
        app.add_resource(fixed);
        let error = prepare_app(&mut app).unwrap_err();
        assert!(matches!(error, ServerLoopError::FixedUpdateDisabled));
    }

    #[test]
    fn rejects_failed_project_startup_before_the_first_tick() {
        let mut app = App::new();
        app.world
            .insert_resource(acacia_runtime::StartupFailure::new(
                "startup world is invalid",
            ));

        let error = prepare_app(&mut app).unwrap_err();

        assert!(
            matches!(error, ServerLoopError::Startup(message) if message.contains("startup world is invalid"))
        );
    }
}

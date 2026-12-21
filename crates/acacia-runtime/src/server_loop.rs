use std::time::{Duration, Instant};

use acacia_app::{App, AppExit, ShutdownError, TickPanic, Time};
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

#[derive(Debug, thiserror::Error)]
pub enum ServerLoopError {
    #[error("dedicated-server startup failed: {0}")]
    Startup(#[source] crate::StartupError),
    #[cfg(feature = "acacia-http-server")]
    #[error("dedicated-server HTTP server fatal error: {0}")]
    HttpFatal(String),
    #[error("fixed timestep must be finite and greater than zero, got {fixed_delta_secs}")]
    InvalidFixedTimestep { fixed_delta_secs: f32 },
    #[error("fixed timestep max_iterations must be greater than zero")]
    FixedUpdateDisabled,
    #[error("failed to install signal handler: {0}")]
    SignalHandler(#[source] ctrlc::Error),
    #[error("{0}")]
    Tick(#[source] TickPanic),
    #[error("dedicated-server shutdown failed: {0}")]
    Shutdown(#[source] ShutdownError),
    #[error("dedicated-server run failed: {run}; shutdown also failed: {shutdown}")]
    RunAndShutdown {
        #[source]
        run: Box<ServerLoopError>,
        shutdown: ShutdownError,
    },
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

    fn shutdown(mut self) -> Result<(), ShutdownError> {
        let Some(mut app) = self.0.take() else {
            return Ok(());
        };
        app.shutdown()
    }
}

impl Drop for ServerAppOwner {
    fn drop(&mut self) {
        if let Some(mut app) = self.0.take()
            && let Err(error) = app.shutdown()
        {
            tracing::error!("dedicated-server shutdown failed during drop: {error}");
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
    if let Some(failure) = app.world.get_resource::<crate::StartupError>() {
        return Err(ServerLoopError::Startup(failure.clone()));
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
    // Bind the clone before branching: `get_resource` hands back a read guard
    // whose temporary would otherwise outlive the match and still be holding
    // the world when the None arm reaches for it mutably.
    let existing = app.world.get_resource::<AppExit>().map(|exit| exit.clone());
    match existing {
        Some(exit) => exit,
        None => {
            let exit = AppExit::default();
            app.world.insert_resource(exit.clone());
            exit
        }
    }
}

fn advance_tick(app: &mut App, timing: ServerLoopTiming) -> Result<(), ServerLoopError> {
    if let Some(time) = app.world.get_resource_mut::<Time>() {
        acacia_app::engine::TimeState::of_mut(time).advance_seconds_before_schedule(timing.fixed_delta_secs);
    }
    app.world.resource_mut::<FixedTimestep>().delta_secs = timing.fixed_delta_secs;
    app.update_guarded().map_err(ServerLoopError::Tick)?;
    #[cfg(feature = "acacia-http-server")]
    if let Some(error) = app
        .world
        .get_resource::<acacia_http_server::HttpServer>()
        .and_then(|server| server.fatal_error())
    {
        return Err(ServerLoopError::HttpFatal(error));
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
#[path = "tests/server_loop/mod.rs"]
mod tests;

use super::App;

impl App {
    /// Run one frame: initialize (if needed) + execute schedule.
    pub fn update(&mut self) {
        self.process_lib_reloads();
        self.schedule.run_once(&mut self.world);
    }

    /// Run one frame like [`update`](Self::update), but catch a panic from any
    /// system (e.g. a panicking script) so a host loop can recover instead of
    /// aborting the process. On a caught panic the world is left as the unwind
    /// left it; callers should stop driving this `App` (play mode: exit the
    /// session; viewport: skip the frame) rather than assume a clean state.
    /// The scripting layer's `DeferredDispatchGuard` already drains its command
    /// queues during the unwind, so the deferred-command state stays consistent.
    pub fn update_guarded(&mut self) -> Result<(), TickPanic> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.update())).map_err(
            |payload| TickPanic {
                message: panic_message(payload),
            },
        )
    }

    /// Initialize the schedule and run exactly one frame.
    ///
    /// Windowed/editor runtimes should drive their own loop and call
    /// `update()` for subsequent frames.
    pub fn run_once(&mut self) {
        self.schedule.initialize(&mut self.world);
        self.update();
    }

    /// Compatibility alias for `run_once()`.
    ///
    /// This does not enter a long-running loop. The real game loop is driven
    /// by the window/editor runtime.
    pub fn run(&mut self) {
        self.run_once();
    }
}

/// Error returned by [`App::update_guarded`] when a system panicked during the
/// tick. Carries the panic payload's message for logging.
#[derive(Debug, Clone)]
pub struct TickPanic {
    pub message: String,
}

impl std::fmt::Display for TickPanic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "engine tick panicked: {}", self.message)
    }
}

impl std::error::Error for TickPanic {}

/// Best-effort extraction of a human-readable message from a panic payload.
/// Rust's `panic!`/`unwrap`/`expect` produce `&'static str` or `String`
/// payloads; anything else falls back to a fixed label.
fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic with non-string payload".to_string()
    }
}

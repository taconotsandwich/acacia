use super::App;
use acacia_ecs::FrameExecution;

#[cfg(feature = "std")]
use alloc::{
    boxed::Box,
    string::{String, ToString},
};
#[cfg(feature = "std")]
use core::any::Any;
#[cfg(feature = "std")]
use core::panic::AssertUnwindSafe;

impl App {
    /// Run one frame: initialize (if needed) + execute schedule.
    pub fn update(&mut self) {
        self.run_frame(FrameExecution::UpdateAndRender);
    }

    /// Execute the requested update and rendering halves of one frame.
    pub fn run_frame(&mut self, execution: FrameExecution) {
        #[cfg(all(not(target_arch = "wasm32"), feature = "hot-reload"))]
        if execution.updates() {
            self.process_lib_reloads();
        }
        if execution.updates()
            && let Some(mut queue) = self.world.get_resource_mut::<acacia_events::EngineEventQueue>()
        {
            queue.begin_frame();
        }
        self.schedule.run_frame(&mut self.world, execution);
        if execution.updates() {
            super::signals::publish_signal_events(&mut self.world);
        }
    }

    /// End a frame whose update half ran and whose render half will not, so
    /// the systems that end a rendered frame at `PostRender` still run once.
    pub fn end_unrendered_frame(&mut self) {
        self.schedule.end_unrendered_frame(&mut self.world);
        super::signals::publish_signal_events(&mut self.world);
    }

    /// Run one frame like [`update`](Self::update), but catch a panic from any
    /// system (e.g. a panicking script) so a host loop can recover instead of
    /// aborting the process. On a caught panic the world is left as the unwind
    /// left it; callers should stop driving this `App` (play mode: exit the
    /// session; viewport: skip the frame) rather than assume a clean state.
    /// The scripting layer's `DeferredDispatchGuard` already drains its command
    /// queues during the unwind, so the deferred-command state stays consistent.
    #[cfg(feature = "std")]
    pub fn update_guarded(&mut self) -> Result<(), TickPanic> {
        self.run_frame_guarded(FrameExecution::UpdateAndRender)
    }

    /// Run selected frame phases while converting a system panic into an error.
    #[cfg(feature = "std")]
    pub fn run_frame_guarded(&mut self, execution: FrameExecution) -> Result<(), TickPanic> {
        self.guarded(|app| app.run_frame(execution))
    }

    /// End an unrendered frame while converting a system panic into an error.
    #[cfg(feature = "std")]
    pub fn end_unrendered_frame_guarded(&mut self) -> Result<(), TickPanic> {
        self.guarded(Self::end_unrendered_frame)
    }

    #[cfg(feature = "std")]
    fn guarded(&mut self, work: impl FnOnce(&mut Self)) -> Result<(), TickPanic> {
        std::panic::catch_unwind(AssertUnwindSafe(|| work(self))).map_err(|payload| TickPanic {
            message: panic_message(payload),
        })
    }

    /// Initialize the schedule and run exactly one frame.
    ///
    /// Windowed/editor runtimes should drive their own loop and call
    /// `update()` for subsequent frames.
    pub fn run_once(&mut self) {
        self.schedule.initialize(&mut self.world);
        self.update();
    }
}

/// Error returned by [`App::update_guarded`] when a system panicked during the
/// tick. Carries the panic payload's message for logging.
#[cfg(feature = "std")]
#[derive(Debug, Clone, thiserror::Error)]
#[error("engine tick panicked: {message}")]
pub struct TickPanic {
    pub message: String,
}

/// Best-effort extraction of a human-readable message from a panic payload.
/// Rust's `panic!`/`unwrap`/`expect` produce `&'static str` or `String`
/// payloads; anything else falls back to a fixed label.
#[cfg(feature = "std")]
fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic with non-string payload".to_string()
    }
}

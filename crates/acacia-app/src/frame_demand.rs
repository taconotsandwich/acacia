use alloc::sync::Arc;
use alloc::task::Wake;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use core::task::Waker;
use core::time::Duration;

#[cfg(feature = "std")]
use alloc::collections::BTreeSet;
#[cfg(feature = "std")]
use std::sync::{Mutex, PoisonError};

use acacia_ecs::Resource;

#[cfg(feature = "std")]
use crate::time::{ClockInstant, clock_after, clock_until};
use crate::{FrameRenderMode, FrameUpdateMode};

/// Thread-safe update and rendering demand shared by the runtime and host loop.
#[derive(Clone)]
pub struct FrameDemand {
    state: Arc<FrameDemandState>,
}

struct FrameDemandState {
    update_mode: AtomicU8,
    render_mode: AtomicU8,
    update_requested: AtomicBool,
    render_requested: AtomicBool,
    #[cfg(feature = "std")]
    waker: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// The earliest pending timed update request.
    #[cfg(feature = "std")]
    timed_update: Mutex<Option<ClockInstant>>,
    /// The numbers of the windows asked for one by one.
    #[cfg(feature = "std")]
    window_renders: Mutex<BTreeSet<u64>>,
}

impl FrameDemand {
    /// Create demand state for the selected runtime policies.
    pub fn new(update_mode: FrameUpdateMode, render_mode: FrameRenderMode) -> Self {
        Self {
            state: Arc::new(FrameDemandState {
                update_mode: AtomicU8::new(update_mode as u8),
                render_mode: AtomicU8::new(render_mode as u8),
                update_requested: AtomicBool::new(true),
                render_requested: AtomicBool::new(true),
                #[cfg(feature = "std")]
                waker: Mutex::new(None),
                #[cfg(feature = "std")]
                timed_update: Mutex::new(None),
                #[cfg(feature = "std")]
                window_renders: Mutex::new(BTreeSet::new()),
            }),
        }
    }

    /// Current update policy.
    pub fn update_mode(&self) -> FrameUpdateMode {
        FrameUpdateMode::from_u8(self.state.update_mode.load(Ordering::Acquire))
            .expect("FrameDemand stores only valid update modes")
    }

    /// Change the update policy.
    pub fn set_update_mode(&self, mode: FrameUpdateMode) {
        let previous = self.state.update_mode.swap(mode as u8, Ordering::AcqRel);
        if previous != mode as u8 && mode == FrameUpdateMode::Continuous {
            self.wake();
        }
    }

    /// Current rendering policy.
    pub fn render_mode(&self) -> FrameRenderMode {
        FrameRenderMode::from_u8(self.state.render_mode.load(Ordering::Acquire))
            .expect("FrameDemand stores only valid render modes")
    }

    /// Change the rendering policy.
    pub fn set_render_mode(&self, mode: FrameRenderMode) {
        let previous = self.state.render_mode.swap(mode as u8, Ordering::AcqRel);
        if previous != mode as u8 && mode == FrameRenderMode::Continuous {
            self.wake();
        }
    }

    /// Request one update when updates are on demand. The frame draws the
    /// windows the update asks for.
    pub fn request_update(&self) {
        if !self.state.update_requested.swap(true, Ordering::AcqRel) && self.update_mode() == FrameUpdateMode::OnDemand
        {
            self.wake();
        }
    }

    /// Request one rendered frame of every window when rendering is on demand.
    pub fn request_render(&self) {
        if !self.state.render_requested.swap(true, Ordering::AcqRel) && self.render_mode() == FrameRenderMode::OnDemand
        {
            self.wake();
        }
    }

    /// Request one rendered frame of one window when rendering is on demand,
    /// by the number of its id. An update that changed what a window shows
    /// asks for it here, and the frame it belongs to draws the window.
    pub fn request_window_render(&self, window: u64) {
        #[cfg(feature = "std")]
        if self.window_renders().insert(window) && self.render_mode() == FrameRenderMode::OnDemand {
            self.wake();
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = window;
            self.request_render();
        }
    }

    /// Consume the windows asked for one by one.
    #[cfg(feature = "std")]
    pub fn take_window_renders(&self) -> BTreeSet<u64> {
        core::mem::take(&mut *self.window_renders())
    }

    #[cfg(feature = "std")]
    fn window_renders(&self) -> std::sync::MutexGuard<'_, BTreeSet<u64>> {
        self.state.window_renders.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Request both one update and one rendered frame of every window.
    pub fn request_frame(&self) {
        let update_was_pending = self.state.update_requested.swap(true, Ordering::AcqRel);
        let render_was_pending = self.state.render_requested.swap(true, Ordering::AcqRel);
        let update_needs_wake = !update_was_pending && self.update_mode() == FrameUpdateMode::OnDemand;
        let render_needs_wake = !render_was_pending && self.render_mode() == FrameRenderMode::OnDemand;
        if update_needs_wake || render_needs_wake {
            self.wake();
        }
    }

    /// Request one update once `delay` has passed, for work that falls due
    /// later, such as a hover delay or a timeout. Only the earliest pending
    /// deadline is kept, and frames that run before it leave it pending.
    pub fn request_update_after(&self, delay: Duration) {
        if delay.is_zero() {
            self.request_update();
            return;
        }
        #[cfg(feature = "std")]
        {
            let Some(deadline) = clock_after(delay) else {
                return;
            };
            {
                let mut timed_update = self.state.timed_update.lock().unwrap_or_else(PoisonError::into_inner);
                if timed_update.is_some_and(|pending| pending <= deadline) {
                    return;
                }
                *timed_update = Some(deadline);
            }
            // A sleeping host must learn the new deadline to wake for it.
            if self.update_mode() == FrameUpdateMode::OnDemand {
                self.wake();
            }
        }
        #[cfg(not(feature = "std"))]
        self.request_update();
    }

    /// Time left until the earliest timed update request falls due: zero once
    /// it is due, `None` while none is pending.
    pub fn time_until_timed_update(&self) -> Option<Duration> {
        #[cfg(feature = "std")]
        {
            self.state
                .timed_update
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .map(clock_until)
        }
        #[cfg(not(feature = "std"))]
        {
            None
        }
    }

    /// A task waker that requests one update each time it is woken, so work
    /// finishing on another thread is taken in at once. The update asks for
    /// what it changes on screen.
    pub fn waker(&self) -> Waker {
        Waker::from(Arc::new(UpdateRequestWaker(self.clone())))
    }

    /// Whether an update is continuously enabled or explicitly pending.
    pub fn has_update_work(&self) -> bool {
        self.has_untimed_update_work() || self.timed_update_due()
    }

    /// [`Self::has_update_work`] without a timed update that has come due. That
    /// deadline is on the wall clock, so a host running the app on a clock of its
    /// own asks this instead.
    pub fn has_untimed_update_work(&self) -> bool {
        self.update_mode() == FrameUpdateMode::Continuous || self.state.update_requested.load(Ordering::Acquire)
    }

    /// Whether rendering is continuously enabled or explicitly pending.
    pub fn has_render_work(&self) -> bool {
        self.render_mode() == FrameRenderMode::Continuous
            || self.state.render_requested.load(Ordering::Acquire)
            || self.has_window_renders()
    }

    #[cfg(feature = "std")]
    fn has_window_renders(&self) -> bool {
        !self.window_renders().is_empty()
    }

    #[cfg(not(feature = "std"))]
    fn has_window_renders(&self) -> bool {
        false
    }

    /// Consume the work due for one host-loop iteration, except the windows
    /// asked for one by one ([`Self::take_window_renders`]).
    pub fn take_work(&self) -> FrameWork {
        let timed = self.take_due_timed_update();
        let update_requested = self.state.update_requested.swap(false, Ordering::AcqRel);
        let render_requested = self.state.render_requested.swap(false, Ordering::AcqRel);
        let update = self.update_mode() == FrameUpdateMode::Continuous || update_requested || timed;
        let render = self.render_mode() == FrameRenderMode::Continuous || render_requested;
        FrameWork { update, render, timed }
    }

    fn timed_update_due(&self) -> bool {
        self.time_until_timed_update()
            .is_some_and(|remaining| remaining.is_zero())
    }

    #[cfg(feature = "std")]
    fn take_due_timed_update(&self) -> bool {
        let mut timed_update = self.state.timed_update.lock().unwrap_or_else(PoisonError::into_inner);
        let due = timed_update.is_some_and(|deadline| clock_until(deadline).is_zero());
        if due {
            *timed_update = None;
        }
        due
    }

    #[cfg(not(feature = "std"))]
    fn take_due_timed_update(&self) -> bool {
        false
    }

    /// Install the callback used to wake a sleeping host event loop.
    #[cfg(feature = "std")]
    pub fn set_waker(&self, waker: impl Fn() + Send + Sync + 'static) {
        *self.state.waker.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(waker));
    }

    #[cfg(feature = "std")]
    fn wake(&self) {
        let waker = self.state.waker.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(waker) = waker {
            waker();
        }
    }

    #[cfg(not(feature = "std"))]
    fn wake(&self) {}
}

impl Default for FrameDemand {
    fn default() -> Self {
        Self::new(FrameUpdateMode::Continuous, FrameRenderMode::Continuous)
    }
}

impl Resource for FrameDemand {}

struct UpdateRequestWaker(FrameDemand);

impl Wake for UpdateRequestWaker {
    fn wake(self: Arc<Self>) {
        self.0.request_update();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.request_update();
    }
}

/// Work selected for one host-loop iteration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameWork {
    pub update: bool,
    pub render: bool,
    /// Whether a timed update request fell due for it.
    pub timed: bool,
}

#[cfg(test)]
#[path = "tests/frame_demand/mod.rs"]
mod tests;

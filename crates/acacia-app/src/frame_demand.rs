use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[cfg(feature = "std")]
use std::sync::{Mutex, PoisonError};

use acacia_ecs::Resource;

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

    /// Request one update when updates are on demand.
    pub fn request_update(&self) {
        if !self.state.update_requested.swap(true, Ordering::AcqRel)
            && self.update_mode() == FrameUpdateMode::OnDemand
        {
            self.wake();
        }
    }

    /// Request one rendered frame when rendering is on demand.
    pub fn request_render(&self) {
        if !self.state.render_requested.swap(true, Ordering::AcqRel)
            && self.render_mode() == FrameRenderMode::OnDemand
        {
            self.wake();
        }
    }

    /// Request both one update and one rendered frame.
    pub fn request_frame(&self) {
        let update_was_pending = self.state.update_requested.swap(true, Ordering::AcqRel);
        let render_was_pending = self.state.render_requested.swap(true, Ordering::AcqRel);
        let update_needs_wake =
            !update_was_pending && self.update_mode() == FrameUpdateMode::OnDemand;
        let render_needs_wake =
            !render_was_pending && self.render_mode() == FrameRenderMode::OnDemand;
        if update_needs_wake || render_needs_wake {
            self.wake();
        }
    }

    /// Whether an update is continuously enabled or explicitly pending.
    pub fn has_update_work(&self) -> bool {
        self.update_mode() == FrameUpdateMode::Continuous
            || self.state.update_requested.load(Ordering::Acquire)
    }

    /// Whether rendering is continuously enabled or explicitly pending.
    pub fn has_render_work(&self) -> bool {
        self.render_mode() == FrameRenderMode::Continuous
            || self.state.render_requested.load(Ordering::Acquire)
    }

    /// Consume the work due for one host-loop iteration.
    pub fn take_work(&self) -> FrameWork {
        let update_requested = self.state.update_requested.swap(false, Ordering::AcqRel);
        let render_requested = self.state.render_requested.swap(false, Ordering::AcqRel);
        let update = self.update_mode() == FrameUpdateMode::Continuous || update_requested;
        let render = self.render_mode() == FrameRenderMode::Continuous || render_requested;
        FrameWork { update, render }
    }

    /// Install the callback used to wake a sleeping host event loop.
    #[cfg(feature = "std")]
    pub fn set_waker(&self, waker: impl Fn() + Send + Sync + 'static) {
        *self
            .state
            .waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(waker));
    }

    #[cfg(feature = "std")]
    fn wake(&self) {
        let waker = self
            .state
            .waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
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

/// Work selected for one host-loop iteration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameWork {
    pub update: bool,
    pub render: bool,
}

#[cfg(test)]
#[path = "tests/frame_demand/mod.rs"]
mod tests;

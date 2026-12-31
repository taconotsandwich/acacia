//! Scene ownership is independent of the process-wide application callbacks.
//! A connection generation distinguishes a reconnect from a foreground resume.

#[derive(Debug, PartialEq, Eq)]
enum WindowAttachment {
    Unchanged,
    Visible,
    KeyAndVisible,
}

impl WindowAttachment {
    fn for_scene(already_attached: bool, make_key: bool) -> Self {
        if already_attached {
            Self::Unchanged
        } else if make_key {
            Self::KeyAndVisible
        } else {
            Self::Visible
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct SceneState {
    pub connection: Option<u64>,
    pub active: bool,
    pub surface_epoch: u64,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Transition {
    pub detach: bool,
    pub suspend: bool,
    pub resume: bool,
}

impl SceneState {
    pub fn is_ready(self, live: Self) -> bool {
        live.active && live == self
    }

    pub fn window_focused(self, key_window: bool) -> bool {
        self.connection.is_some() && self.active && key_window
    }

    pub fn transition_to(&mut self, next: Self) -> Transition {
        let replaced = self.connection != next.connection;
        let invalidated = self.surface_epoch != next.surface_epoch;
        let transition = Transition {
            detach: replaced && self.connection.is_some(),
            suspend: self.active && (!next.active || replaced || invalidated),
            resume: next.connection.is_some() && next.active && (!self.active || replaced || invalidated),
        };
        *self = next;
        transition
    }
}

/// How an iOS application lifecycle callback delivers its signal when the
/// UIKit scene may be inactive or awaiting synchronization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum IosLifecycleDelivery {
    /// The scene is active and synchronized; the ordinary loop delivers the
    /// requested update, and the pending latch catches a deactivation before
    /// that update runs.
    DeferToLoop,
    /// The scene is not ready, so the loop would sleep without updating; run
    /// an unrendered update immediately, tearing down an inactive scene first
    /// when UIKit has already deactivated it.
    DeliverNow { sync_inactive_scene: bool },
}

/// Tracks iOS application lifecycle signals (`suspended` and `memory_warning`)
/// that must still reach an unrendered update when `!SceneState::is_ready`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct IosLifecycleGate {
    pending_suspend: bool,
    pending_memory_warning: bool,
}

impl IosLifecycleGate {
    pub fn on_suspended(&mut self, scene_ready: bool, live_active: bool) -> IosLifecycleDelivery {
        self.pending_suspend = true;
        self.decide(scene_ready, live_active)
    }

    pub fn on_memory_warning(&mut self, scene_ready: bool, live_active: bool) -> IosLifecycleDelivery {
        self.pending_memory_warning = true;
        self.decide(scene_ready, live_active)
    }

    pub fn on_resumed(&mut self) {
        self.pending_suspend = false;
    }

    pub fn on_about_to_wait(&mut self, scene_ready: bool, live_active: bool) -> IosLifecycleDelivery {
        if !scene_ready && (self.pending_suspend || self.pending_memory_warning) {
            self.clear();
            IosLifecycleDelivery::DeliverNow {
                sync_inactive_scene: !live_active,
            }
        } else {
            IosLifecycleDelivery::DeferToLoop
        }
    }

    pub fn on_update_ran(&mut self) {
        self.clear();
    }

    fn decide(&mut self, scene_ready: bool, live_active: bool) -> IosLifecycleDelivery {
        if scene_ready {
            IosLifecycleDelivery::DeferToLoop
        } else {
            self.clear();
            IosLifecycleDelivery::DeliverNow {
                sync_inactive_scene: !live_active,
            }
        }
    }

    fn clear(&mut self) {
        self.pending_suspend = false;
        self.pending_memory_warning = false;
    }
}

#[cfg(target_os = "ios")]
mod native;
#[cfg(target_os = "ios")]
pub(super) use native::{attach_window, detach_window, native_view, register, snapshot};

#[cfg(test)]
#[path = "../tests/event_loop/ios_scene/mod.rs"]
mod tests;

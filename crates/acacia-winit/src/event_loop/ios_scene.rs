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
    pub fn window_focused(self, key_window: bool) -> bool {
        self.connection.is_some() && self.active && key_window
    }

    pub fn transition_to(&mut self, next: Self) -> Transition {
        let replaced = self.connection != next.connection;
        let invalidated = self.surface_epoch != next.surface_epoch;
        let transition = Transition {
            detach: replaced && self.connection.is_some(),
            suspend: self.active && (!next.active || replaced || invalidated),
            resume: next.connection.is_some()
                && next.active
                && (!self.active || replaced || invalidated),
        };
        *self = next;
        transition
    }
}

#[cfg(target_os = "ios")]
mod native;
#[cfg(target_os = "ios")]
pub(super) use native::{attach_window, detach_window, register, snapshot};

#[cfg(test)]
#[path = "../tests/event_loop/ios_scene/mod.rs"]
mod tests;

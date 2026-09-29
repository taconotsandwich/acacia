//! Scene ownership is independent of the process-wide application callbacks.
//! A connection generation distinguishes a reconnect from a foreground resume.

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
mod tests {
    use super::*;

    fn connected(generation: u64, active: bool) -> SceneState {
        SceneState {
            connection: Some(generation),
            active,
            surface_epoch: 0,
        }
    }

    #[test]
    fn first_activation_and_repeated_notifications_do_not_duplicate_startup() {
        let mut state = SceneState::default();
        assert_eq!(
            state.transition_to(connected(1, false)),
            Transition::default()
        );
        assert_eq!(
            state.transition_to(connected(1, true)),
            Transition {
                resume: true,
                ..Default::default()
            }
        );
        assert_eq!(
            state.transition_to(connected(1, true)),
            Transition::default()
        );
    }

    #[test]
    fn background_foreground_preserves_the_connection() {
        let mut state = connected(1, true);
        assert_eq!(
            state.transition_to(connected(1, false)),
            Transition {
                suspend: true,
                ..Default::default()
            }
        );
        assert_eq!(
            state.transition_to(connected(1, false)),
            Transition::default()
        );
        assert_eq!(
            state.transition_to(connected(1, true)),
            Transition {
                resume: true,
                ..Default::default()
            }
        );
    }

    #[test]
    fn reconnect_releases_old_surface_even_if_intermediate_callbacks_coalesce() {
        let mut state = connected(1, true);
        assert_eq!(
            state.transition_to(connected(2, true)),
            Transition {
                detach: true,
                suspend: true,
                resume: true
            }
        );
        assert_eq!(
            state.transition_to(connected(2, true)),
            Transition::default()
        );
    }

    #[test]
    fn disconnect_before_activation_never_starts_rendering() {
        let mut state = connected(1, false);
        assert_eq!(
            state.transition_to(SceneState::default()),
            Transition {
                detach: true,
                ..Default::default()
            }
        );
        assert_eq!(
            state.transition_to(SceneState::default()),
            Transition::default()
        );
    }

    #[test]
    fn coalesced_background_resume_still_rebuilds_the_surface() {
        let mut state = connected(1, true);
        let next = SceneState {
            surface_epoch: 1,
            ..state
        };
        assert_eq!(
            state.transition_to(next),
            Transition {
                detach: false,
                suspend: true,
                resume: true,
            }
        );
        assert_eq!(state.transition_to(next), Transition::default());
    }
}

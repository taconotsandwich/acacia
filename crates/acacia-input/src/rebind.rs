use crate::control_path::{ActionId, ControlPathInterner, InputDeviceId};
use crate::provider::RawInputEvent;
use crate::types::{InputControlBindingKind, InputValue};
use acacia_core::Vector2;

#[derive(Debug, Clone)]
pub struct RebindRequest {
    pub action_id: ActionId,
    pub expected_type: InputControlBindingKind,
    pub cancel_path: Option<String>,
    pub timeout_secs: f64,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum InputRebindStatus {
    Listening,
    Completed { path: String },
    Canceled,
    TimedOut,
    Rejected { path: String },
}

#[derive(Debug)]
struct ActiveRebind {
    request: RebindRequest,
    start_time: f64,
}

#[derive(Debug, Default)]
pub struct RebindState {
    active: Option<ActiveRebind>,
    consumed: Option<(InputDeviceId, String)>,
}

impl RebindState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn start(&mut self, request: RebindRequest, current_time: f64) {
        self.consumed = None;
        self.active = Some(ActiveRebind {
            request,
            start_time: current_time,
        });
    }

    pub fn cancel(&mut self) {
        self.active = None;
        self.consumed = None;
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub(crate) fn take_consumed(&mut self) -> Option<(InputDeviceId, String)> {
        self.consumed.take()
    }

    pub fn poll(
        &mut self,
        events: &[RawInputEvent],
        controls: &ControlPathInterner,
        current_time: f64,
    ) -> InputRebindStatus {
        let Some(active) = &self.active else {
            return InputRebindStatus::Listening;
        };

        if active.request.timeout_secs != 0.0 && current_time - active.start_time > active.request.timeout_secs {
            self.active = None;
            return InputRebindStatus::TimedOut;
        }

        let cancel_path = active.request.cancel_path.as_deref();
        let expected_type = active.request.expected_type;

        for event in events {
            let control = controls.resolve(event.control.0).unwrap_or_default();
            if pointer_motion(control) || !actuated_candidate(&event.value) {
                continue;
            }

            if cancel_path == Some(control) {
                self.consumed = Some((event.device_id, control.to_owned()));
                self.active = None;
                return InputRebindStatus::Canceled;
            }

            let matches = matches!(
                (expected_type, &event.value),
                (InputControlBindingKind::Button, InputValue::Button(_))
                    | (InputControlBindingKind::Axis, InputValue::Axis(_))
                    | (InputControlBindingKind::Vector2, InputValue::Vector2(_))
            );
            if matches {
                let path = control.to_owned();
                self.consumed = Some((event.device_id, path.clone()));
                self.active = None;
                return InputRebindStatus::Completed { path };
            }
        }

        InputRebindStatus::Listening
    }
}

fn actuated_candidate(value: &InputValue) -> bool {
    match value {
        InputValue::Button(pressed) => *pressed,
        InputValue::Axis(value) => value.is_finite() && value.abs() > 0.5,
        InputValue::Vector2(Vector2 { x, y }) => x.is_finite() && y.is_finite() && x.hypot(*y) > 0.5,
        _ => false,
    }
}

fn pointer_motion(path: &str) -> bool {
    let Some(control) = path.strip_prefix("Mouse/") else {
        return false;
    };
    let control = control.strip_prefix("axis/").unwrap_or(control);
    [
        "Position",
        "PositionX",
        "PositionY",
        "Position/X",
        "Position/Y",
        "Delta",
        "DeltaX",
        "DeltaY",
        "Delta/X",
        "Delta/Y",
        "Scroll",
        "ScrollX",
        "ScrollY",
        "Scroll/X",
        "Scroll/Y",
        "ScrollDelta",
        "ScrollDeltaX",
        "ScrollDeltaY",
        "ScrollDelta/X",
        "ScrollDelta/Y",
        "scroll_delta",
        "scroll_delta_x",
        "scroll_delta_y",
        "X",
        "Y",
    ]
    .iter()
    .any(|name| control.eq_ignore_ascii_case(name))
}

pub(crate) mod controls;
pub(crate) mod operations;
pub(crate) mod suppression;
pub use operations::{InputRebind, InputRebindFinished, InputRebindOptions};

pub(crate) mod overrides;
pub(crate) mod parts;
pub(crate) mod processor_overrides;
pub(crate) mod slots;
pub use overrides::InputBindingOverrides;
pub use parts::InputCompositePart;
pub use processor_overrides::InputProcessorOverrides;
pub use slots::{BindingError, InputBindingSlot};

#[cfg(test)]
#[path = "tests/rebind/mod.rs"]
mod tests;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputConflictPolicy {
    #[default]
    Reject,
    Swap,
    Allow,
}

pub(crate) mod codec;
pub use codec::InputOverrideIssue;

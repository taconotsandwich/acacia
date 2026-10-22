use crate::control_path::ActionId;
use crate::provider::RawInputEvent;
use crate::types::{ActionValue, ControlBindingKind};

#[derive(Debug, Clone)]
pub struct RebindRequest {
    pub action_id: ActionId,
    pub expected_type: ControlBindingKind,
    pub cancel_path: Option<String>,
    pub timeout_secs: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RebindStatus {
    Listening,
    Completed { path: String },
    Canceled,
    TimedOut,
}

#[derive(Debug)]
struct ActiveRebind {
    request: RebindRequest,
    start_time: f64,
}

#[derive(Debug)]
pub struct RebindState {
    active: Option<ActiveRebind>,
}

impl RebindState {
    pub fn new() -> Self {
        Self { active: None }
    }

    pub fn start(&mut self, request: RebindRequest, current_time: f64) {
        self.active = Some(ActiveRebind {
            request,
            start_time: current_time,
        });
    }

    pub fn cancel(&mut self) {
        self.active = None;
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn poll(&mut self, events: &[RawInputEvent], current_time: f64) -> RebindStatus {
        let Some(active) = &self.active else {
            return RebindStatus::Listening;
        };

        if current_time - active.start_time > active.request.timeout_secs {
            self.active = None;
            return RebindStatus::TimedOut;
        }

        let cancel_path = active.request.cancel_path.as_deref();
        let expected_type = active.request.expected_type;

        for event in events {
            if let Some(cp) = cancel_path {
                if event.control_path == cp {
                    self.active = None;
                    return RebindStatus::Canceled;
                }
            }

            let matches = match expected_type {
                ControlBindingKind::None => false,
                ControlBindingKind::Button => matches!(&event.value, ActionValue::Bool(true)),
                ControlBindingKind::Axis => {
                    matches!(&event.value, ActionValue::Axis(v) if *v != 0.0)
                }
                ControlBindingKind::Vector2 => {
                    matches!(&event.value, ActionValue::Vector2([x, y]) if *x != 0.0 || *y != 0.0)
                }
            };

            if matches {
                let path = event.control_path.clone();
                self.active = None;
                return RebindStatus::Completed { path };
            }
        }

        RebindStatus::Listening
    }
}

impl Default for RebindState {
    fn default() -> Self {
        Self::new()
    }
}

mod overrides;
pub(crate) mod parts;
pub(crate) mod slots;
pub use overrides::BindingOverrides;
pub use parts::InputCompositePart;
pub use slots::{BindingError, InputBindingSlot};

#[cfg(test)]
#[path = "tests/rebind/mod.rs"]
mod tests;

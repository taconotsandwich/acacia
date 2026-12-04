use crate::accessibility::AccessibilityState;
use crate::control_path::{ControlId, ControlPathInterner};
use crate::intent_log::IntentLog;
use crate::raw::RawDeviceState;

include!("controls.rs");
include!("actions.rs");
include!("passthrough.rs");

mod radius;

mod candidates;

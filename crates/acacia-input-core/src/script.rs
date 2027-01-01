//! Script-facing input vocabulary types.

pub use crate::control_path::{ActionId, InputDeviceId, InputUser, MapId};
pub use crate::cursor::{CursorIcon, CursorMode};
pub use crate::pointer::PointerId;
pub use crate::provider::PlatformUserId;
pub use crate::raw::touch::TouchPhase;
pub use crate::raw::{Key, TextInputPurpose};
pub use crate::types::{
    ActionPhase, GamepadStick, GamepadTrigger, InputControlBindingKind, InputTriggerEffect, InputValue, InputValueKind,
    MotionSensorPermission,
};

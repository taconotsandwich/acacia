#![forbid(unsafe_code)]

pub mod control_path;
pub mod cursor;
pub mod engine;
pub mod hash;
pub mod key_labels;
pub mod layout;
pub mod pointer;
pub mod provider;
pub mod raw;
pub mod script;
pub mod types;
pub mod window_feed;

pub use control_path::{ActionId, ControlId, ControlPathInterner, InputDeviceId, InputUser, MapId};
pub use cursor::{CursorIcon, CursorMode, CursorRequest, CursorState, WindowCursorImage, WindowCursorState};
pub use key_labels::KeyLabels;
pub use layout::{LayoutError, LayoutFile, LayoutTable};
pub use pointer::PointerId;
pub use provider::{
    InputProvider, InputProviderRegistry, InputResolution, PendingInputProviders, ProviderActionEvent,
    QueuedInputEvent, RawInputEvent,
};
pub use raw::Key;
pub use types::{
    AccessibilityMode, ActionPhase, ActionType, CustomValueActuation, CustomValueActuationMode, CustomValueFieldSchema,
    CustomValueSchema, GamepadModel, GamepadStick, GamepadTrigger, InputControlBindingKind, InputTriggerEffect,
    InputValue, InputValueKind, MotionSensorPermission, custom_value_schema_hash, custom_value_type_id,
};

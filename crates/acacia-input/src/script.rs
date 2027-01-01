//! Script-facing API re-exports.

#[cfg(feature = "action-maps")]
pub use crate::BindingError;
pub use crate::GesturePhase;
pub use crate::Input;
#[cfg(feature = "action-maps")]
pub use crate::InputAction;
#[cfg(feature = "action-maps")]
pub use crate::InputActionMap;
#[cfg(feature = "action-maps")]
pub use crate::InputBindingSlot;
#[cfg(feature = "action-maps")]
pub use crate::InputBlocking;
#[cfg(feature = "action-maps")]
pub use crate::InputCompositePart;
#[cfg(feature = "action-maps")]
pub use crate::InputConflictPolicy;
#[cfg(feature = "action-maps")]
pub use crate::InputContext;
#[cfg(feature = "action-maps")]
pub use crate::InputOverrideIssue;
#[cfg(feature = "action-maps")]
pub use crate::InputProcessorOverrides;
#[cfg(feature = "action-maps")]
pub use crate::InputRebind;
#[cfg(feature = "action-maps")]
pub use crate::InputRebindOptions;
#[cfg(feature = "action-maps")]
pub use crate::InputRumbleError;
pub use crate::InputSettings;
#[cfg(feature = "action-maps")]
pub use crate::InputUnpairedDeviceUse;
#[cfg(feature = "action-maps")]
pub use crate::InputUserError;
pub use crate::Keyboard;
pub use crate::KeyboardDevice;
pub use crate::PanGesture;
pub use crate::PinchGesture;
#[cfg(feature = "action-maps")]
pub use crate::context::InputContextError;
#[cfg(feature = "action-maps")]
pub use crate::controls::InputValueType;
pub use crate::device::{InputDevice, InputDeviceChange, InputDeviceChangeKind, InputDeviceLayout, InputLayouts};
pub use crate::device_control::{InputControl, InputControlPath, InputUsage, InputUsages};
#[cfg(feature = "action-maps")]
pub use crate::fixed::{FixedFrameError, InputFixedStepReader};
pub use crate::gamepad::{GamepadAxis, GamepadButton, GamepadDevice};
#[cfg(feature = "action-maps")]
pub use crate::intent_log::InputIntent;
#[cfg(feature = "action-maps")]
pub use crate::mapping::ControlScheme;
pub use crate::motion::{AccelerometerDevice, AttitudeSensorDevice, GyroscopeDevice};
pub use crate::mouse::{Mouse, MouseButton, MouseDevice};
pub use crate::pen::{PenButton, PenDevice};
#[cfg(feature = "action-maps")]
pub use crate::plugin::ControlSchemeChanged;
#[cfg(feature = "action-maps")]
pub use crate::plugin::{ActionEvent, InputActionEvent};
#[cfg(feature = "action-maps")]
pub use crate::rebind::{InputBindingOverrides, InputRebindStatus};
pub use crate::text_session::{TextInputError, TextInputOptions, TextInputSession};
pub use crate::touchscreen::{Touch, Touchscreen, TouchscreenDevice};
pub use acacia_input_core::script::{
    ActionId, ActionPhase, GamepadStick, GamepadTrigger, InputControlBindingKind, InputDeviceId, InputTriggerEffect,
    InputUser, InputValue, InputValueKind, Key, MapId, MotionSensorPermission, PlatformUserId, PointerId,
    TextInputPurpose, TouchPhase,
};
#[cfg(feature = "action-maps")]
pub use acacia_input_macros::controls;

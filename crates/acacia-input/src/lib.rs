#![forbid(unsafe_code)]

// Outside the facade `#[controls]` expands to `::acacia_input::__private`
// paths, which this crate's own tests use too.
extern crate self as acacia_input;

mod device;
mod device_control;
mod gamepad;
pub mod gesture;
pub mod injection;
mod keyboard;
mod motion;
mod mouse;
pub mod multi_tap;
mod pen;
pub mod raw_control;
mod touchscreen;
// The action-map layer. Everything here reads or produces *actions*; none of
// it is on the path from a provider event to `raw_state`, which is why a game
// that reads raw controls can switch the whole group off.
#[cfg(feature = "action-maps")]
pub mod accessibility;
#[cfg(feature = "action-maps")]
mod action_reads;
#[cfg(feature = "action-maps")]
pub mod config;
#[cfg(feature = "action-maps")]
pub mod context;
#[cfg(feature = "action-maps")]
mod controls;
#[cfg(feature = "action-maps")]
pub mod intent_log;
#[cfg(feature = "action-maps")]
pub mod interaction;
#[cfg(feature = "action-maps")]
pub mod mapping;
pub mod plugin;
#[cfg(feature = "action-maps")]
pub mod processor;
pub mod text_edit_keys;
mod text_session;
pub mod ui_bridge;
// `test-support` implies `action-maps`; the bare-`test` arm has to say so
// too, or `--no-default-features` would compile this against a missing layer.
#[cfg(any(all(test, feature = "action-maps"), feature = "test-support"))]
pub mod provider_conformance;
#[cfg(all(
    feature = "gilrs",
    any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_arch = "wasm32"
    )
))]
pub mod provider_gilrs;
#[cfg(feature = "action-maps")]
pub mod rebind;
mod script_cursor;
mod script_session;
#[cfg(feature = "action-maps")]
pub mod snapshot;
#[cfg(feature = "action-maps")]
pub mod ui_actions;

pub use acacia_input_core::{control_path, cursor, hash, layout, pointer, provider, raw, types, window_feed};

pub use acacia_input_core::Key;
#[cfg(feature = "action-maps")]
pub use context::{ContextStack, InputBlocking, InputContext, InputContextDescriptor, InputContextError};
pub use control_path::{ActionId, ControlId, ControlPathInterner, InputDeviceId, InputUser, MapId};
#[cfg(feature = "action-maps")]
pub use controls::{InputAction, InputActionMap, InputActionValue, InputMapFrame};
pub use cursor::{CursorMode, CursorState};
pub use device::{InputDeviceChange, InputDeviceChangeKind};
pub use gesture::{GesturePhase, PanGesture, PinchGesture};
#[cfg(feature = "action-maps")]
pub use intent_log::{InputIntent, IntentLog};
#[cfg(feature = "action-maps")]
pub use interaction::{Interaction, InteractionDescriptor, InteractionParseError, PressMode};
pub use keyboard::{Keyboard, KeyboardDevice};
#[cfg(feature = "action-maps")]
pub use mapping::ActionMapSet;
#[cfg(feature = "action-maps")]
pub use plugin::ActionPhaseEvent;
#[cfg(feature = "action-maps")]
pub use plugin::{ActionEvent, ControlSchemeChanged, FixedInput, InputActionEvent, InputUnpairedDeviceUse};
pub use plugin::{INPUT_POLL_SET, Input, InputPlugin, InputPollError, InputValueLocation};
pub use provider::{
    InputProvider, InputProviderRegistry, InputResolution, ProviderActionEvent, QueuedInputEvent, RawInputEvent,
};
pub use script_cursor::CursorError;
#[cfg(feature = "action-maps")]
pub use snapshot::{FrameActionState, FrameInput};
pub use text_session::{TextInputError, TextInputOptions, TextInputSession};
pub use types::{
    AccessibilityMode, ActionPhase, ActionType, ActionValueParts, CustomValueActuation, CustomValueActuationMode,
    CustomValueFieldSchema, CustomValueSchema, GamepadModel, GamepadStick, GamepadTrigger, InputControlBindingKind,
    InputTriggerEffect, InputValue, InputValueKind, MotionSensorPermission, custom_value_schema_hash,
    custom_value_type_id,
};

pub mod engine;
pub mod script;

#[doc(hidden)]
pub mod __private {
    //! What `#[controls]` expands to. Not part of the public API.

    #[cfg(feature = "action-maps")]
    pub use crate::controls::{InputAction, InputActionMap, InputMapFrame};
    #[cfg(feature = "action-maps")]
    pub use crate::fixed::{FixedFrameSample, InputButtonState};
    pub use crate::{ActionId, InputValue, MapId};

    /// The handle of action `id` at `path`, whose value type is `kind`
    /// (numbered as `InputValueKind::ffi_kind` numbers it) named `value`.
    #[cfg(feature = "action-maps")]
    pub const fn input_action_from_generated<T>(
        id: u64,
        path: &'static str,
        kind: u8,
        value: &'static str,
    ) -> crate::InputAction<T> {
        crate::InputAction::from_generated(id, path, crate::controls::InputValueType::from_generated(kind, value))
    }

    #[cfg(feature = "action-maps")]
    pub const fn input_action_map_from_generated(id: u64, name: &'static str) -> crate::InputActionMap {
        crate::InputActionMap::from_generated(id, name)
    }
}

/// The catalog type name of an input action map asset: the `type` header of an
/// `.acaciadata` file whose maps `InputState::prepare_asset_maps` merges.
pub const INPUT_ACTION_MAP_ASSET_TYPE: &str = "acacia.input.inputactionmap";

#[cfg(test)]
#[path = "tests/asset_type.rs"]
mod asset_type_tests;

#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/provider/mod.rs"]
mod provider_tests;

/// Ungated: the raw path is the contract a build without `action-maps` keeps.
#[cfg(test)]
#[path = "tests/raw_only/mod.rs"]
mod raw_only_tests;

pub mod project_input;
mod settings;
pub use settings::InputSettings;

#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/lib/mod.rs"]
mod tests;

mod devices;
pub mod layouts;
#[cfg(feature = "action-maps")]
mod user_reads;
#[cfg(feature = "action-maps")]
pub mod users;
#[cfg(feature = "action-maps")]
pub use users::InputUserError;

#[cfg(feature = "action-maps")]
pub use rebind::{BindingError, InputBindingSlot, InputCompositePart, InputProcessorOverrides};

#[cfg(feature = "action-maps")]
pub use rebind::{InputRebind, InputRebindFinished, InputRebindOptions};

#[cfg(feature = "action-maps")]
pub use rebind::InputConflictPolicy;

#[cfg(feature = "action-maps")]
pub use rebind::InputOverrideIssue;

#[cfg(feature = "action-maps")]
pub mod fixed;
#[cfg(feature = "action-maps")]
pub use fixed::InputButtonState;

#[cfg(feature = "action-maps")]
pub use plugin::InputRumbleError;

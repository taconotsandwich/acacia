#![forbid(unsafe_code)]

// `#[controls]` expands to `::acacia_input::` paths, which this crate's own
// tests use too.
extern crate self as acacia_input;

pub mod injection;
pub mod raw_control;
// The action-map layer. Everything here reads or produces *actions*; none of
// it is on the path from a provider event to `raw_state`, which is why a game
// that reads raw controls can switch the whole group off.
#[cfg(feature = "action-maps")]
pub mod accessibility;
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
#[cfg(feature = "action-maps")]
pub mod snapshot;

pub use acacia_input_core::{control_path, cursor, hash, layout, pointer, provider, raw, types};

#[cfg(feature = "action-maps")]
pub use acacia_input_macros::controls;
#[cfg(feature = "action-maps")]
pub use context::{
    ContextStack, InputBlocking, InputContext, InputContextDescriptor, InputContextError,
};
pub use control_path::{ActionId, ControlId, ControlPathInterner, DeviceId, InputUser, MapId};
#[cfg(feature = "action-maps")]
pub use controls::{InputAction, InputActionMap, InputActionValue, InputMapFrame};
pub use cursor::{CursorLockMode, CursorMode, CursorState};
#[cfg(feature = "action-maps")]
pub use intent_log::{ActionIntent, IntentLog};
#[cfg(feature = "action-maps")]
pub use interaction::{Interaction, InteractionDescriptor, PressMode};
#[cfg(feature = "action-maps")]
pub use mapping::ActionMapSet;
#[cfg(feature = "action-maps")]
#[doc(hidden)]
pub use plugin::ActionPhaseEvent;
#[cfg(feature = "action-maps")]
pub use plugin::{
    ActionEvent, FixedInput, InputActionEvent, InputUnpairedDeviceUse, SchemeChangedEvent,
};
pub use plugin::{InputPlugin, InputPollError, InputResource, InputValueLocation};
pub use provider::{
    InputProvider, InputProviderRegistry, InputResolution, ProviderActionEvent, QueuedInputEvent,
    RawInputEvent,
};
#[cfg(feature = "action-maps")]
pub use snapshot::{FrameActionState, FrameInput};
pub use types::*;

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
pub mod users;
#[cfg(feature = "action-maps")]
pub use users::InputUserError;

#[cfg(feature = "action-maps")]
pub use rebind::{BindingError, InputBindingSlot, InputCompositePart};

#[cfg(feature = "action-maps")]
pub use rebind::{InputRebind, InputRebindFinished, InputRebindOptions};

#[cfg(feature = "action-maps")]
pub use rebind::InputConflictPolicy;

#[cfg(feature = "action-maps")]
pub use rebind::InputOverrideIssue;

#[cfg(feature = "action-maps")]
#[doc(hidden)]
pub mod fixed;
#[cfg(feature = "action-maps")]
pub use fixed::FixedButtonState;

#[cfg(feature = "action-maps")]
pub use plugin::InputRumbleError;

//! Cross-crate engine plumbing for `acacia-input`.

#[cfg(feature = "action-maps")]
use acacia_input_core::cursor::CursorRequest;

pub use acacia_input_core::engine::{
    ActionValueParts, action_value_parts, input_control_binding_kind_number, input_value_kind_from_editor_name,
    input_value_kind_number, input_value_kind_type_id,
};

pub use crate::plugin::InputState;
pub use crate::script_cursor::{
    CheckedCursorIcon, CheckedCursorPicture, apply_set_cursor, apply_set_cursor_icon, check_set_cursor,
    check_set_cursor_icon, check_set_cursor_values, clear_cursor_request, withdraw_cursor_picture,
};
pub use crate::script_session::RUST_SCRIPT_SESSION;

use crate::Input;
#[cfg(feature = "action-maps")]
use crate::InputUser;
#[cfg(feature = "action-maps")]
use crate::context::{InputContext, InputContextDescriptor};
#[cfg(feature = "action-maps")]
use crate::mapping::{ActionMapSet, ControlScheme};
#[cfg(feature = "action-maps")]
use crate::rebind::{InputBindingOverrides, InputRebind};

/// An input service with no providers and no action maps.
pub fn input_new() -> Input {
    Input::new()
}

/// The number a context keeps for as long as it is on its user's stack.
#[cfg(feature = "action-maps")]
pub fn input_context_id(context: &InputContext) -> u32 {
    context.id
}

#[cfg(feature = "action-maps")]
pub fn input_context_descriptor(context: &InputContext) -> &InputContextDescriptor {
    &context.descriptor
}

#[cfg(feature = "action-maps")]
pub fn input_context_owns_pointer(context: &InputContext) -> bool {
    context.owns_pointer()
}

#[cfg(feature = "action-maps")]
pub fn input_context_cursor_request(context: &InputContext) -> Option<&CursorRequest> {
    context.cursor_request()
}

#[cfg(feature = "action-maps")]
pub fn input_context_is_text_input(context: &InputContext) -> bool {
    context.is_text_input()
}

#[cfg(feature = "action-maps")]
pub fn input_context_claims_all_keys(context: &InputContext) -> bool {
    context.claims_all_keys()
}

#[cfg(feature = "action-maps")]
pub fn input_context_claimed_keys(context: &InputContext) -> &[String] {
    context.claimed_keys()
}

#[cfg(feature = "action-maps")]
pub fn control_scheme_new(name: impl Into<String>, requires: Vec<String>, default: bool) -> ControlScheme {
    ControlScheme {
        name: name.into(),
        requires,
        default,
    }
}

#[cfg(feature = "action-maps")]
pub fn control_scheme_requires(scheme: &ControlScheme) -> &[String] {
    &scheme.requires
}

#[cfg(feature = "action-maps")]
pub fn control_scheme_default(scheme: &ControlScheme) -> bool {
    scheme.default
}

#[cfg(feature = "action-maps")]
pub fn input_rebind_from_raw(user: InputUser, id: u64) -> InputRebind {
    InputRebind::from_raw(user, id)
}

#[cfg(feature = "action-maps")]
pub fn apply_binding_overrides(overrides: &InputBindingOverrides, maps: &mut ActionMapSet) {
    overrides.apply(maps);
}

/// The number of `error` in the C# enum `BindingError`.
#[cfg(feature = "action-maps")]
pub fn binding_error_number(error: &crate::BindingError) -> u32 {
    use crate::BindingError;
    match error {
        BindingError::InvalidUser(_) => 0,
        BindingError::InvalidSlot => 1,
        BindingError::InvalidPart => 2,
        BindingError::EmptyPath => 3,
        BindingError::Conflict => 4,
        BindingError::ReservedForTextEditing { .. } => 5,
        BindingError::UnknownAction => 6,
        BindingError::InvalidProcessorOverrides => 7,
        BindingError::InvalidTimeout => 8,
    }
}

/// The number of `error` in the C# enum `InputRumbleError`.
#[cfg(feature = "action-maps")]
pub fn rumble_error_number(error: &crate::InputRumbleError) -> u32 {
    use crate::InputRumbleError;
    match error {
        InputRumbleError::InvalidUser(_) => 0,
        InputRumbleError::InvalidIntensity => 1,
        InputRumbleError::InvalidDuration => 2,
        InputRumbleError::InvalidCurve => 3,
        InputRumbleError::InvalidTriggerEffect => 4,
        InputRumbleError::InvalidColor => 5,
    }
}

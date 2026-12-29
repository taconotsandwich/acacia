//! Cross-crate engine plumbing for `acacia-input`.

#[cfg(feature = "action-maps")]
use acacia_input_core::cursor::CursorRequest;

pub use crate::plugin::InputState;
pub use crate::script_cursor::{
    CheckedCursorIcon, CheckedCursorPicture, apply_clear_cursor_request, apply_set_cursor, apply_set_cursor_icon,
    apply_set_cursor_icon_input, apply_set_cursor_icon_state, apply_set_cursor_state, check_set_cursor,
    check_set_cursor_icon, check_set_cursor_values,
};
pub use crate::script_session::RUST_SCRIPT_SESSION;

#[cfg(feature = "action-maps")]
use crate::InputUser;
#[cfg(feature = "action-maps")]
use crate::context::{InputContext, InputContextDescriptor};
#[cfg(feature = "action-maps")]
use crate::mapping::{ActionMapSet, ControlScheme};
#[cfg(feature = "action-maps")]
use crate::rebind::{InputBindingOverrides, InputRebind};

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

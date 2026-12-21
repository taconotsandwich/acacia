//! Cross-crate engine plumbing for `acacia-input`.

pub use crate::plugin::InputState;

#[cfg(feature = "action-maps")]
pub use action_maps::*;

#[cfg(feature = "action-maps")]
mod action_maps {
    use acacia_input_core::cursor::CursorRequest;

    use crate::InputUser;
    use crate::context::{InputContext, InputContextDescriptor};
    use crate::controls::{InputAction, InputActionValue};
    use crate::intent_log::IntentLog;
    use crate::mapping::{ActionMapSet, ControlScheme};
    use crate::rebind::{InputBindingOverrides, InputRebind};

    pub fn input_context_descriptor(context: &InputContext) -> &InputContextDescriptor {
        &context.descriptor
    }

    pub fn input_context_owns_pointer(context: &InputContext) -> bool {
        context.owns_pointer()
    }

    pub fn input_context_cursor_request(context: &InputContext) -> Option<&CursorRequest> {
        context.cursor_request()
    }

    pub fn input_context_is_text_input(context: &InputContext) -> bool {
        context.is_text_input()
    }

    pub fn input_context_claims_all_keys(context: &InputContext) -> bool {
        context.claims_all_keys()
    }

    pub fn input_context_claimed_keys(context: &InputContext) -> &[String] {
        context.claimed_keys()
    }

    pub fn control_scheme_new(name: impl Into<String>, requires: Vec<String>, default: bool) -> ControlScheme {
        ControlScheme {
            name: name.into(),
            requires,
            default,
        }
    }

    pub fn control_scheme_requires(scheme: &ControlScheme) -> &[String] {
        &scheme.requires
    }

    pub fn control_scheme_default(scheme: &ControlScheme) -> bool {
        scheme.default
    }

    pub fn input_rebind_from_raw(user: InputUser, id: u64) -> InputRebind {
        InputRebind::from_raw(user, id)
    }

    pub fn input_action_value<T: InputActionValue>(action: InputAction<T>, log: &IntentLog) -> T {
        action.value(log)
    }

    pub fn apply_binding_overrides(overrides: &InputBindingOverrides, maps: &mut ActionMapSet) {
        overrides.apply(maps);
    }
}

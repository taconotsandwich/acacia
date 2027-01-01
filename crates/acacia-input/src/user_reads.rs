//! What a script reads and writes for one input user: its platform account,
//! scheme and devices, the contexts it pushes, its intent trace, and how its
//! bindings show.

use acacia_core::AssetId;

use crate::context::{InputBlocking, InputContext, InputContextDescriptor, InputContextError};
use crate::device::InputDevice;
use crate::intent_log::InputIntent;
use crate::mapping::ControlScheme;
use crate::provider::PlatformUserId;
use crate::script_session::RUST_SCRIPT_SESSION;
use crate::{BindingError, Input, InputActionMap, InputBindingSlot, InputUser, InputUserError};

impl Input {
    /// Whether the user exists: a removed user, or one never added, is not
    /// valid.
    pub fn user_is_valid(&self, user: InputUser) -> bool {
        self.state.user(user).is_ok()
    }

    /// Opens the binding panel of the providers whose devices the user
    /// holds, and returns whether one opened. The panel's callback runs
    /// before this returns, while the script holds `Input`.
    pub fn open_binding_panel(&mut self, user: InputUser) -> Result<bool, InputUserError> {
        let panel = self.state.binding_panel(user)?;
        Ok(panel.is_some_and(crate::provider::InputBindingPanel::open))
    }

    /// The platform account of the first device the user holds that has one.
    pub fn user_platform_user(&self, user: InputUser) -> Option<PlatformUserId> {
        self.state.user_platform_user(user)
    }

    /// The control scheme the user plays with.
    pub fn scheme(&self, user: InputUser) -> Option<&ControlScheme> {
        let name = self.state.user(user).ok()?.active_scheme.as_deref()?;
        self.state.action_maps.schemes.iter().find(|scheme| scheme.name == name)
    }

    /// The devices paired with the user.
    pub fn paired_devices(&self, user: InputUser) -> Vec<InputDevice> {
        let Ok(state) = self.state.user(user) else {
            return Vec::new();
        };
        state
            .paired_devices()
            .filter_map(|device| self.state.device_description(device))
            .map(|device| InputDevice::of(self.state.layouts(), device))
            .collect()
    }

    /// Pushes a context that makes `map` active for the user, above the
    /// contexts of lower `priority`, until it is popped or the Rust scripts'
    /// session ends.
    pub fn push_context(
        &mut self,
        user: InputUser,
        map: InputActionMap,
        priority: i32,
        blocking: InputBlocking,
    ) -> Result<InputContext, InputContextError> {
        let state = self.state.user_mut(user).map_err(|_| InputContextError::UnknownUser)?;
        state.context_stack.push_for_session(
            InputContextDescriptor {
                name: map.name().to_owned(),
                priority,
                map: map.name().to_owned(),
                blocking,
            },
            RUST_SCRIPT_SESSION,
        )
    }

    /// Pops the user's context `context`; false when it is no longer on the
    /// user's stack.
    pub fn pop_context(&mut self, user: InputUser, context: &InputContext) -> bool {
        self.state
            .user_mut(user)
            .is_ok_and(|state| state.context_stack.pop(context.id).is_some())
    }

    /// Whether `context` is still on the user's stack.
    pub fn context_is_active(&self, user: InputUser, context: &InputContext) -> bool {
        self.state
            .user(user)
            .is_ok_and(|state| state.context_stack.iter().any(|active| active.id == context.id))
    }

    /// Copies the user's intents after sequence `since` into `destination`,
    /// oldest first, and returns how many there are in all.
    pub fn read_trace(&self, user: InputUser, since: u64, destination: &mut [InputIntent]) -> usize {
        let Ok(state) = self.state.user(user) else {
            return 0;
        };
        let trace = state.intent_log.read_trace(since);
        let count = trace.len().min(destination.len());
        destination[..count].clone_from_slice(&trace[..count]);
        trace.len()
    }

    /// The name the bound device shows for the slot's control.
    pub fn binding_display_name(&self, slot: &InputBindingSlot) -> Result<String, BindingError> {
        self.state.binding_display_name(slot)
    }

    /// The texture the bound device shows for the slot's control.
    pub fn binding_glyph(&self, slot: &InputBindingSlot) -> Option<AssetId> {
        self.state.binding_glyph(slot)
    }
}

#[cfg(test)]
#[path = "tests/user_reads.rs"]
mod tests;

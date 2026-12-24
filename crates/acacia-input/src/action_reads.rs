//! What a script reads from a typed action: its value, phase and recent
//! history, for the user the handle names.

use std::time::Duration;

use crate::controls::{InputAction, InputActionValue};
use crate::intent_log::{InputIntent, IntentLog};
use crate::mapping::ControlScheme;
use crate::types::ActionPhase;
use crate::{BindingError, Input, InputBindingSlot, InputCompositePart, InputProcessorOverrides, InputValue};

impl<T: InputActionValue> InputAction<T> {
    /// Whether the handle names an action and its user exists.
    pub fn is_valid(self, input: &Input) -> bool {
        self.id().0 != 0 && input.state.user(self.user()).is_ok()
    }

    /// Whether the action's value is away from rest.
    pub fn is_actuated(self, input: &Input) -> bool {
        self.log(input).is_some_and(|log| log.is_pressed(self.id()))
    }

    /// The action's phase in the latest frame.
    pub fn phase(self, input: &Input) -> ActionPhase {
        self.log(input)
            .map_or(ActionPhase::Waiting, |log| log.phase(self.id(), input.state.frame))
    }

    /// How long the action has been in its phase.
    pub fn phase_duration(self, input: &Input) -> Duration {
        let seconds = self
            .log(input)
            .map_or(0.0, |log| log.phase_duration(self.id(), input.state.time));
        Duration::try_from_secs_f64(seconds).unwrap_or_default()
    }

    /// The action's value as the user's bindings produced it, of any kind.
    pub fn raw_value(self, input: &Input) -> InputValue {
        self.log(input).map_or(InputValue::None, |log| {
            input
                .state
                .validated_action_value(self.id(), log.current_value(self.id()))
        })
    }

    /// The action's value, or the type's default when its value is of
    /// another kind.
    pub fn value(self, input: &Input) -> T
    where
        T: Default,
    {
        self.read_value_or_default(input, T::default())
    }

    /// The action's value, when it is of the handle's kind.
    pub fn read(self, input: &Input) -> Option<T> {
        T::try_from_value(&self.raw_value(input))
    }

    /// The action's value, or `default` when it is of another kind.
    pub fn read_value_or_default(self, input: &Input, default: T) -> T {
        self.read(input).unwrap_or(default)
    }

    /// Whether the action performed within the last `window`.
    pub fn was_performed_within(self, input: &Input, window: Duration) -> bool {
        self.log(input)
            .is_some_and(|log| log.was_performed_within(self.id(), input.state.time, window.as_secs_f64()))
    }

    /// Whether the action was canceled within the last `window`.
    pub fn was_canceled_within(self, input: &Input, window: Duration) -> bool {
        self.log(input)
            .is_some_and(|log| log.was_released_within(self.id(), input.state.time, window.as_secs_f64()))
    }

    /// How many times the action started within the last `window`.
    pub fn press_count(self, input: &Input, window: Duration) -> u32 {
        self.log(input).map_or(0, |log| {
            log.press_count(self.id(), input.state.time, window.as_secs_f64())
        })
    }

    /// Copies the action's intents within the last `window` into
    /// `destination`, oldest first, and returns how many it copied.
    pub fn read_history(self, input: &Input, destination: &mut [InputIntent], window: Duration) -> usize {
        let Some(log) = self.log(input) else {
            return 0;
        };
        let history = log.read_history(self.id(), input.state.time, window.as_secs_f64());
        let count = history.len().min(destination.len());
        destination[..count].clone_from_slice(&history[..count]);
        count
    }

    /// How many bindings the action has under `scheme`.
    pub fn binding_count(self, input: &Input, scheme: &ControlScheme) -> Result<usize, BindingError> {
        input.state.binding_count(self.user(), self.id(), &scheme.name)
    }

    /// The `index`th binding of the action under `scheme`, or the `part` of
    /// it for a composite.
    pub fn binding(
        self,
        input: &Input,
        scheme: &ControlScheme,
        part: InputCompositePart,
        index: u32,
    ) -> Result<InputBindingSlot, BindingError> {
        input
            .state
            .binding_slot(self.user(), self.id(), &scheme.name, index, part)
    }

    /// The user's processor overrides for the action: its sensitivity,
    /// invert and dead zone settings, the defaults until set.
    pub fn processor_overrides(self, input: &Input) -> Result<InputProcessorOverrides, BindingError> {
        input.state.processor_overrides(self.user(), self.id())
    }

    /// Sets the user's processor overrides for the action, applied over its
    /// authored processors from the next input frame. They save and load
    /// with the user's binding overrides.
    pub fn set_processor_overrides(
        self,
        input: &mut Input,
        overrides: InputProcessorOverrides,
    ) -> Result<(), BindingError> {
        input.state.set_processor_overrides(self.user(), self.id(), overrides)
    }

    fn log(self, input: &Input) -> Option<&IntentLog> {
        input.state.user(self.user()).ok().map(|user| &user.intent_log)
    }
}

#[cfg(test)]
#[path = "tests/action_reads.rs"]
mod tests;

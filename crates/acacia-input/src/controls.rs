//! The typed handles and frames `#[controls]` generates from an input
//! asset.

use std::marker::PhantomData;

use crate::fixed::{FixedButtonState, FixedFrameSample};
use crate::{ActionId, ActionValue, IntentLog, MapId};

/// One map of an input asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InputActionMap {
    id: MapId,
    name: &'static str,
}

impl InputActionMap {
    #[doc(hidden)]
    pub const fn from_generated(id: u64, name: &'static str) -> Self {
        Self {
            id: MapId(id),
            name,
        }
    }

    /// The xxh64 of the map's key: its `id` when set, else its name.
    pub const fn id(self) -> MapId {
        self.id
    }

    /// The map's name, for logs and display.
    pub const fn name(self) -> &'static str {
        self.name
    }
}

/// One action of an input asset, typed by the value it reads.
pub struct InputAction<T> {
    id: ActionId,
    path: &'static str,
    value: PhantomData<fn() -> T>,
}

impl<T> InputAction<T> {
    #[doc(hidden)]
    pub const fn from_generated(id: u64, path: &'static str) -> Self {
        Self {
            id: ActionId(id),
            path,
            value: PhantomData,
        }
    }

    /// The xxh64 of the action's key: its `id` when set, else
    /// `"<map key>/<action name>"`.
    pub const fn id(self) -> ActionId {
        self.id
    }

    /// `"Gameplay/Jump"`: the map and action names, for logs and display.
    pub const fn path(self) -> &'static str {
        self.path
    }
}

impl<T: InputActionValue> InputAction<T> {
    /// The action's value in one user's intent log.
    pub fn value(self, log: &IntentLog) -> T {
        T::from_value(&log.current_value(self.id))
    }
}

impl<T> Clone for InputAction<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for InputAction<T> {}

impl<T> PartialEq for InputAction<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T> Eq for InputAction<T> {}

impl<T> std::hash::Hash for InputAction<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl<T> std::fmt::Debug for InputAction<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InputAction")
            .field("id", &self.id)
            .field("path", &self.path)
            .finish()
    }
}

/// A value an action handle reads: `bool` for a button, `f32` for an axis,
/// `[f32; 2]` for a 2D vector, and the untyped value for the rest.
pub trait InputActionValue: Sized {
    fn from_value(value: &ActionValue) -> Self;
}

impl InputActionValue for bool {
    fn from_value(value: &ActionValue) -> Self {
        value.as_bool()
    }
}

impl InputActionValue for f32 {
    fn from_value(value: &ActionValue) -> Self {
        value.as_f32()
    }
}

impl InputActionValue for [f32; 2] {
    fn from_value(value: &ActionValue) -> Self {
        value.as_vec2()
    }
}

impl InputActionValue for ActionValue {
    fn from_value(value: &ActionValue) -> Self {
        value.clone()
    }
}

/// One map's frame at a fixed step, as `#[controls]` lays it out.
pub trait InputMapFrame: Sized + 'static {
    /// The map the frame samples.
    const MAP: MapId;

    #[doc(hidden)]
    fn from_sample(sample: &FixedFrameSample) -> Self;
}

impl FixedFrameSample {
    #[doc(hidden)]
    pub fn action_value<T: InputActionValue>(&self, action: ActionId) -> T {
        self.actions
            .iter()
            .find(|sample| sample.action == action)
            .map_or_else(
                || T::from_value(&ActionValue::None),
                |sample| T::from_value(&sample.value),
            )
    }

    #[doc(hidden)]
    pub fn action_button(&self, action: ActionId) -> FixedButtonState {
        self.actions
            .iter()
            .find(|sample| sample.action == action)
            .map(|sample| sample.button.clone())
            .unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "tests/controls/mod.rs"]
mod tests;

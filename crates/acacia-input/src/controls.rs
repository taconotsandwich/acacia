//! The typed handles and frames `#[controls]` generates from an input
//! asset.

use std::marker::PhantomData;

use acacia_input_core::engine::input_value_kind_type_id;

use crate::fixed::{FixedFrameSample, InputButtonState};
use crate::{ActionId, InputUser, InputValue, InputValueKind, MapId};

/// One map of an input asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InputActionMap {
    id: MapId,
    name: &'static str,
}

impl InputActionMap {
    pub(crate) const fn from_generated(id: u64, name: &'static str) -> Self {
        Self { id: MapId(id), name }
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

/// The value type an input asset declares for an action, and the type `T`
/// a handle reads it as.
pub struct InputValueType<T> {
    /// The kind, numbered as `input_value_kind_number` numbers it.
    kind: u8,
    name: &'static str,
    value: PhantomData<fn() -> T>,
}

impl<T> InputValueType<T> {
    pub(crate) const fn from_generated(kind: u8, name: &'static str) -> Self {
        Self {
            kind,
            name,
            value: PhantomData,
        }
    }

    /// The kind of value the action carries; a custom kind names its type.
    pub fn kind(self) -> InputValueKind {
        match self.kind {
            0 => InputValueKind::None,
            1 => InputValueKind::Button,
            2 => InputValueKind::Axis,
            3 => InputValueKind::Vector2,
            4 => InputValueKind::Vector3,
            5 => InputValueKind::Quaternion,
            6 => InputValueKind::Pose,
            _ => InputValueKind::Custom(self.name.to_owned()),
        }
    }

    /// The value type's name: `Value` for an untyped action, the built-in
    /// kind's name, or the custom type's name.
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// The id of a custom value type, the hash of its name; 0 for a built-in
    /// kind.
    pub fn type_id(self) -> u64 {
        input_value_kind_type_id(&self.kind())
    }

    /// The same value type, read as an untyped value.
    const fn untyped(self) -> InputValueType<InputValue> {
        InputValueType {
            kind: self.kind,
            name: self.name,
            value: PhantomData,
        }
    }
}

impl<T: InputActionValue> InputValueType<T> {
    /// `value` as `T`, when it is exactly of that kind.
    pub fn read(self, value: &InputValue) -> Option<T> {
        T::try_from_value(value)
    }
}

impl<T> Clone for InputValueType<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for InputValueType<T> {}

impl<T> PartialEq for InputValueType<T> {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.name == other.name
    }
}

impl<T> Eq for InputValueType<T> {}

impl<T> std::hash::Hash for InputValueType<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.name.hash(state);
    }
}

impl<T> std::fmt::Debug for InputValueType<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InputValueType")
            .field("kind", &self.kind())
            .field("name", &self.name)
            .finish()
    }
}

/// One action of an input asset for one user, typed by the value it reads.
/// A generated handle names the primary user.
pub struct InputAction<T> {
    user: InputUser,
    id: ActionId,
    path: &'static str,
    value_type: InputValueType<T>,
}

impl<T> InputAction<T> {
    pub(crate) const fn from_generated(id: u64, path: &'static str, value_type: InputValueType<T>) -> Self {
        let user = match InputUser::from_index(0) {
            Some(user) => user,
            None => unreachable!(),
        };
        Self {
            user,
            id: ActionId(id),
            path,
            value_type,
        }
    }

    /// The user the handle reads.
    pub const fn user(self) -> InputUser {
        self.user
    }

    /// The same action for `user`.
    pub const fn with_user(self, user: InputUser) -> Self {
        Self { user, ..self }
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

    /// The value type the input asset declares for the action.
    pub const fn value_type(self) -> InputValueType<T> {
        self.value_type
    }

    /// The same action for the same user, reading its untyped value.
    pub const fn untyped(self) -> InputAction<InputValue> {
        InputAction {
            user: self.user,
            id: self.id,
            path: self.path,
            value_type: self.value_type.untyped(),
        }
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
        self.user == other.user && self.id == other.id
    }
}

impl<T> Eq for InputAction<T> {}

impl<T> std::hash::Hash for InputAction<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.user.hash(state);
        self.id.hash(state);
    }
}

impl<T> std::fmt::Debug for InputAction<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InputAction")
            .field("user", &self.user)
            .field("id", &self.id)
            .field("path", &self.path)
            .field("value_type", &self.value_type)
            .finish()
    }
}

/// A value an action handle reads: `bool` for a button, `f32` for an axis,
/// `[f32; 2]` for a 2D vector, and the untyped value for the rest.
pub trait InputActionValue: Sized {
    /// The value, converted from another kind where it has to be: a fixed
    /// step frame reads every action as its handle's type.
    fn from_value(value: &InputValue) -> Self;

    /// The value, when it is exactly of this kind.
    fn try_from_value(value: &InputValue) -> Option<Self>;
}

impl InputActionValue for bool {
    fn from_value(value: &InputValue) -> Self {
        value.button()
    }

    fn try_from_value(value: &InputValue) -> Option<Self> {
        match value {
            InputValue::Button(value) => Some(*value),
            _ => None,
        }
    }
}

impl InputActionValue for f32 {
    fn from_value(value: &InputValue) -> Self {
        value.axis()
    }

    fn try_from_value(value: &InputValue) -> Option<Self> {
        match value {
            InputValue::Axis(value) => Some(*value),
            _ => None,
        }
    }
}

impl InputActionValue for [f32; 2] {
    fn from_value(value: &InputValue) -> Self {
        value.vector2().to_array()
    }

    fn try_from_value(value: &InputValue) -> Option<Self> {
        match value {
            InputValue::Vector2(value) => Some((*value).to_array()),
            _ => None,
        }
    }
}

impl InputActionValue for InputValue {
    fn from_value(value: &InputValue) -> Self {
        value.clone()
    }

    fn try_from_value(value: &InputValue) -> Option<Self> {
        Some(value.clone())
    }
}

/// One map's frame at a fixed step, as `#[controls]` lays it out.
pub trait InputMapFrame: Sized + 'static {
    /// The map the frame samples.
    const MAP: MapId;

    fn from_sample(sample: &FixedFrameSample) -> Self;
}

impl FixedFrameSample {
    pub fn action_value<T: InputActionValue>(&self, action: ActionId) -> T {
        self.actions.iter().find(|sample| sample.action == action).map_or_else(
            || T::from_value(&InputValue::None),
            |sample| T::from_value(&sample.value),
        )
    }

    pub fn action_button(&self, action: ActionId) -> InputButtonState {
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

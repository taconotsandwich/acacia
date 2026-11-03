//! Temporary parameter values that leave when their owner exits, without
//! overwriting anything newer. Overrides stack per parameter: the newest write
//! shows, and when the last owner leaves the value from before them returns. A
//! value that differs from the top of a stack was written by something else
//! after it, and that write stands.

use acacia_core::playback::PlaybackOwner;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::Animator3D;
use crate::graph::parameter::{AnimationParameters, ParameterLayout};

/// How many owned values one animator holds at a time, across all parameters.
pub const MAX_PARAMETER_OVERRIDES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ParameterValue {
    Float(f32),
    Bool(bool),
    Int(i32),
    Vec3(Vec3),
}

impl ParameterValue {
    /// Bitwise, so an unchanged NaN-free value compares equal to itself exactly.
    fn same(self, other: Self) -> bool {
        match (self, other) {
            (Self::Float(left), Self::Float(right)) => left.to_bits() == right.to_bits(),
            (Self::Bool(left), Self::Bool(right)) => left == right,
            (Self::Int(left), Self::Int(right)) => left == right,
            (Self::Vec3(left), Self::Vec3(right)) => {
                left.to_array().map(f32::to_bits) == right.to_array().map(f32::to_bits)
            }
            _ => false,
        }
    }

    fn same_kind(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    fn is_finite(self) -> bool {
        match self {
            Self::Float(value) => value.is_finite(),
            Self::Vec3(value) => value.is_finite(),
            Self::Bool(_) | Self::Int(_) => true,
        }
    }

    fn read(
        self,
        parameters: &AnimationParameters,
        layout: &ParameterLayout,
        name: &str,
    ) -> Option<Self> {
        Some(match self {
            Self::Float(_) => Self::Float(parameters.float(layout.float_index(name)?)),
            Self::Bool(_) => Self::Bool(parameters.bool_val(layout.bool_index(name)?)),
            Self::Int(_) => Self::Int(parameters.int(layout.int_index(name)?)),
            Self::Vec3(_) => Self::Vec3(parameters.vec3(layout.vec3_index(name)?)),
        })
    }

    fn write(self, parameters: &mut AnimationParameters, layout: &ParameterLayout, name: &str) {
        match self {
            Self::Float(value) => parameters.set_float(layout, name, value),
            Self::Bool(value) => parameters.set_bool(layout, name, value),
            Self::Int(value) => parameters.set_int(layout, name, value),
            Self::Vec3(value) => parameters.set_vec3(layout, name, value),
        };
    }
}

/// One parameter with owned values on it: what it held before them, then each
/// owner's value in write order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverriddenParameter {
    name: String,
    base: ParameterValue,
    entries: Vec<(PlaybackOwner, ParameterValue)>,
}

impl OverriddenParameter {
    fn top(&self) -> Option<ParameterValue> {
        self.entries.last().map(|(_, value)| *value)
    }
}

pub(super) fn is_valid(overrides: &[OverriddenParameter]) -> bool {
    let total: usize = overrides.iter().map(|stack| stack.entries.len()).sum();
    total <= MAX_PARAMETER_OVERRIDES
        && overrides.iter().all(|stack| {
            !stack.entries.is_empty()
                && stack.base.is_finite()
                && stack.entries.iter().all(|(owner, value)| {
                    *owner != PlaybackOwner::NONE
                        && value.is_finite()
                        && value.same_kind(stack.base)
                })
        })
}

impl Animator3D {
    /// Write a parameter on behalf of `owner` until [`Self::release_owner`]. A
    /// later write by the same owner replaces its value. False for no owner, an
    /// unknown parameter or kind, a non-finite value, or when the animator is
    /// already at [`MAX_PARAMETER_OVERRIDES`].
    pub fn set_owned_parameter(
        &mut self,
        owner: PlaybackOwner,
        name: &str,
        value: ParameterValue,
    ) -> bool {
        if owner == PlaybackOwner::NONE || !value.is_finite() {
            return false;
        }
        let Some(current) = value.read(&self.parameters, &self.parameter_layout, name) else {
            return false;
        };
        let held = self
            .parameter_overrides
            .iter()
            .position(|stack| stack.name == name && stack.base.same_kind(value));
        let holds_entry = held.is_some_and(|index| {
            let stack = &self.parameter_overrides[index];
            stack.top().is_some_and(|top| top.same(current))
                && stack.entries.iter().any(|(other, _)| *other == owner)
        });
        let total: usize = self
            .parameter_overrides
            .iter()
            .map(|stack| stack.entries.len())
            .sum();
        if !holds_entry && total >= MAX_PARAMETER_OVERRIDES {
            return false;
        }
        let index = held.unwrap_or_else(|| {
            self.parameter_overrides.push(OverriddenParameter {
                name: name.to_owned(),
                base: current,
                entries: Vec::new(),
            });
            self.parameter_overrides.len() - 1
        });
        let stack = &mut self.parameter_overrides[index];
        if stack.top().is_some_and(|top| !top.same(current)) {
            // Something else wrote after the last override: that is the value to
            // return to, and the overrides under it are history.
            stack.base = current;
            stack.entries.clear();
        }
        stack.entries.retain(|(other, _)| *other != owner);
        stack.entries.push((owner, value));
        value.write(&mut self.parameters, &self.parameter_layout, name);
        true
    }

    pub(super) fn release_owned_parameters(&mut self, owner: PlaybackOwner) {
        let Self {
            parameter_overrides,
            parameters,
            parameter_layout,
            ..
        } = self;
        parameter_overrides.retain_mut(|stack| {
            let Some(position) = stack.entries.iter().position(|(other, _)| *other == owner) else {
                return true;
            };
            let current = stack.base.read(parameters, parameter_layout, &stack.name);
            let unchanged =
                current.is_some_and(|current| stack.top().is_some_and(|top| top.same(current)));
            if !unchanged {
                return false;
            }
            let was_top = position + 1 == stack.entries.len();
            stack.entries.remove(position);
            if was_top {
                stack
                    .top()
                    .unwrap_or(stack.base)
                    .write(parameters, parameter_layout, &stack.name);
            }
            !stack.entries.is_empty()
        });
    }
}

#[cfg(test)]
#[path = "../tests/components/parameter_overrides.rs"]
mod tests;

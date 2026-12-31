//! Parameter reads and writes that borrow the animator, for the 2D and the 3D
//! animator exports.
//!
//! A deferred set queues its interned name and value and notes the value in a small
//! per-entity overlay, so later reads in the same dispatch observe it without
//! a copy of the animator.

use core::mem::discriminant;

use acacia_animation_core::AnimationParameterName;
use acacia_core::Entity;
use acacia_ecs::Component;
use acacia_scripting_core::checked_write::{read_component_noted, write_component_noted};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiVec3, StatusCode, script_commands};

/// A value a deferred set wrote. A trigger has no getter and is never held.
#[derive(Clone, Copy)]
pub enum ParameterValue {
    Float(f32),
    Bool(bool),
    Int(i32),
    Vec3(FfiVec3),
}

impl ParameterValue {
    pub fn float(self) -> Option<f32> {
        match self {
            Self::Float(value) => Some(value),
            _ => None,
        }
    }

    pub fn bool(self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(value),
            _ => None,
        }
    }

    pub fn int(self) -> Option<i32> {
        match self {
            Self::Int(value) => Some(value),
            _ => None,
        }
    }

    pub fn vec3(self) -> Option<FfiVec3> {
        match self {
            Self::Vec3(value) => Some(value),
            _ => None,
        }
    }
}

/// The values one entity's deferred sets wrote in this dispatch: the newest
/// per name and kind. A graph declares few parameters, so a scan finds one.
type NotedParameters = Vec<(AnimationParameterName, ParameterValue)>;

/// Where one animator component keeps what a script's deferred writes changed.
pub struct ParameterAccess {
    /// Overlay key of the animator a script sees.
    pub animator_overlay: &'static str,
    /// Overlay key of the parameter values its deferred sets wrote.
    pub parameter_overlay: &'static str,
    /// The error when the entity has no animator.
    pub missing: &'static str,
}

impl ParameterAccess {
    /// Read the parameter `name` of `entity`'s animator as a script sees it: the
    /// value a deferred set wrote in this dispatch, or the animator's own.
    /// `unknown` is the error when the graph declares no such parameter.
    pub fn read<C: Component, T>(
        &self,
        entity: Entity,
        name: AnimationParameterName,
        pick: fn(ParameterValue) -> Option<T>,
        current: fn(&C, AnimationParameterName) -> Option<T>,
        unknown: &'static str,
    ) -> Result<T, StatusCode> {
        read_component_noted(
            entity,
            self.animator_overlay,
            self.missing,
            || self.noted(entity, name, pick).map(Some),
            |animator: &C| current(animator, name),
        )?
        .ok_or_else(|| {
            set_last_error(unknown);
            StatusCode::InvalidArgument
        })
    }

    /// Validate and apply a parameter write to `entity`'s animator. Inside a
    /// deferred dispatch the checked write is queued, and `noted` names the
    /// value later reads in the dispatch observe.
    pub fn write<C, V>(
        &self,
        entity: Entity,
        check: impl FnOnce(&C) -> Result<V, &'static str>,
        apply: impl Fn(&mut C, V) + Send + Sync + 'static,
        noted: impl FnOnce(&V) -> Option<(AnimationParameterName, ParameterValue)>,
    ) -> StatusCode
    where
        C: Component,
        V: Send + Sync + 'static,
    {
        write_component_noted(entity, self.animator_overlay, self.missing, check, apply, |validated| {
            if let Some((name, value)) = noted(validated) {
                self.note(entity, name, value);
            }
        })
    }

    /// Take the values deferred sets wrote to `entity` in this dispatch, for a
    /// write that brings them into the animator the script sees.
    pub fn take_noted(&self, entity: Entity) -> Vec<(AnimationParameterName, ParameterValue)> {
        script_commands::overlay_change_value(entity, self.parameter_overlay, |noted: &mut NotedParameters| {
            core::mem::take(noted)
        })
        .unwrap_or_default()
    }

    fn note(&self, entity: Entity, name: AnimationParameterName, value: ParameterValue) {
        script_commands::overlay_update_value(entity, self.parameter_overlay, |noted: &mut NotedParameters| {
            let held = noted
                .iter_mut()
                .find(|(known, held)| *known == name && discriminant(held) == discriminant(&value));
            match held {
                Some((_, held)) => *held = value,
                None => noted.push((name, value)),
            }
        });
    }

    fn noted<T>(
        &self,
        entity: Entity,
        name: AnimationParameterName,
        pick: fn(ParameterValue) -> Option<T>,
    ) -> Option<T> {
        script_commands::overlay_read_value(entity, self.parameter_overlay, |noted: &NotedParameters| {
            noted
                .iter()
                .filter(|(known, _)| *known == name)
                .find_map(|(_, value)| pick(*value))
        })
        .flatten()
    }
}

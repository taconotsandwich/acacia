//! Parameter reads and writes that borrow the animator.
//!
//! A deferred set queues its interned name and value and notes the value in a small
//! per-entity overlay, so later reads in the same dispatch observe it without
//! a copy of the animator.

use core::mem::discriminant;

use acacia_animation_core::AnimationParameterName;
use acacia_animation3d::components::Animator3D;
use acacia_core::Entity;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::checked_write::write_component;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::script_commands;
use glam::Vec3;

use crate::{ANIMATOR3D_OVERLAY, MISSING_ANIMATOR3D};

const PARAMETERS_OVERLAY: &str = "acacia.animation3d.animator3d.parameters";

/// A value a deferred set wrote. A trigger has no getter and is never held.
#[derive(Clone, Copy)]
pub(super) enum ParameterValue {
    Float(f32),
    Bool(bool),
    Int(i32),
    Vec3(Vec3),
}

impl ParameterValue {
    pub(super) fn float(self) -> Option<f32> {
        match self {
            Self::Float(value) => Some(value),
            _ => None,
        }
    }

    pub(super) fn bool(self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(value),
            _ => None,
        }
    }

    pub(super) fn int(self) -> Option<i32> {
        match self {
            Self::Int(value) => Some(value),
            _ => None,
        }
    }

    pub(super) fn vec3(self) -> Option<Vec3> {
        match self {
            Self::Vec3(value) => Some(value),
            _ => None,
        }
    }
}

/// The values one entity's deferred sets wrote in this dispatch: the newest
/// per name and kind. A graph declares few parameters, so a scan finds one.
#[derive(Default)]
struct PendingParameters {
    values: Vec<(AnimationParameterName, ParameterValue)>,
}

fn record_pending(entity: Entity, name: AnimationParameterName, value: ParameterValue) {
    script_commands::overlay_update_value(entity, PARAMETERS_OVERLAY, |pending: &mut PendingParameters| {
        let held = pending
            .values
            .iter_mut()
            .find(|(known, held)| *known == name && discriminant(held) == discriminant(&value));
        match held {
            Some((_, held)) => *held = value,
            None => pending.values.push((name, value)),
        }
    });
}

fn pending_value<T>(entity: Entity, name: AnimationParameterName, pick: fn(ParameterValue) -> Option<T>) -> Option<T> {
    script_commands::overlay_read_value(entity, PARAMETERS_OVERLAY, |pending: &PendingParameters| {
        pending
            .values
            .iter()
            .filter(|(known, _)| *known == name)
            .find_map(|(_, value)| pick(*value))
    })
    .flatten()
}

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn dead_entity() -> StatusCode {
    set_last_error("entity is not alive");
    StatusCode::EntityDead
}

fn missing_animator() -> StatusCode {
    set_last_error(MISSING_ANIMATOR3D);
    StatusCode::ComponentNotFound
}

fn rejected(error: &str) -> StatusCode {
    set_last_error(error);
    StatusCode::InvalidArgument
}

/// Read the parameter `name` of `entity`'s animator as a script sees it: the
/// value a deferred set wrote in this dispatch, or the animator's own.
/// `unknown` is the error when the graph declares no such parameter.
pub(super) fn read_parameter<T>(
    entity: Entity,
    name: AnimationParameterName,
    pick: fn(ParameterValue) -> Option<T>,
    current: fn(&Animator3D, AnimationParameterName) -> Option<T>,
    unknown: &'static str,
) -> Result<T, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            return Err(dead_entity());
        }
        if script_commands::is_deferred() {
            if let Some(value) = pending_value(entity, name, pick) {
                return Ok(value);
            }
            let pending = script_commands::overlay_read_value(entity, ANIMATOR3D_OVERLAY, |animator: &Animator3D| {
                current(animator, name)
            });
            if let Some(value) = pending {
                return value.ok_or_else(|| rejected(unknown));
            }
        }
        let Some(animator) = world.get_component::<Animator3D>(entity) else {
            return Err(missing_animator());
        };
        current(&animator, name).ok_or_else(|| rejected(unknown))
    })
    .unwrap_or_else(|| Err(no_world()))
}

/// Validate and apply a parameter write to `entity`'s animator. Inside a
/// deferred dispatch the checked write is queued, and `pending` names the
/// value later reads in the dispatch observe.
pub(super) fn write_parameter<V>(
    entity: Entity,
    check: impl Fn(&Animator3D) -> Result<V, &'static str>,
    apply: impl Fn(&mut Animator3D, V) + Send + Sync + 'static,
    pending: impl FnOnce(&V) -> Option<(AnimationParameterName, ParameterValue)>,
) -> StatusCode
where
    V: Clone + Send + Sync + 'static,
{
    if !script_commands::is_deferred() {
        return write_component(entity, ANIMATOR3D_OVERLAY, MISSING_ANIMATOR3D, check, apply);
    }

    let checked = read_world(|world| {
        if !world.is_alive(entity) {
            return Err(dead_entity());
        }
        let seen = script_commands::overlay_read_value(entity, ANIMATOR3D_OVERLAY, &check);
        let checked = match seen {
            Some(checked) => checked,
            None => match world.get_component::<Animator3D>(entity) {
                Some(animator) => check(&animator),
                None => return Err(missing_animator()),
            },
        };
        checked.map_err(rejected)
    });
    let validated = match checked {
        Some(Ok(validated)) => validated,
        Some(Err(status)) => return status,
        None => return no_world(),
    };
    if let Some((name, value)) = pending(&validated) {
        record_pending(entity, name, value);
    }
    script_commands::push_world_command(move |world| {
        if world.is_alive(entity)
            && let Some(mut animator) = world.get_component_mut::<Animator3D>(entity)
        {
            apply(&mut animator, validated);
        }
    });
    StatusCode::Ok
}

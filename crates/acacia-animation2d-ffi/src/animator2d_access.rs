//! How the `Animator2D` exports read and write the animator a script sees.
//!
//! Reads and checks borrow it. In a deferred dispatch a parameter set notes its
//! value beside the animator, and any other write changes one copy of the
//! animator that the first such write makes. Making that copy brings the noted
//! values into it, and later parameter sets go to the copy, so the newest write
//! is the one a read finds.

use acacia_animation_core::AnimationParameterName;
use acacia_animation_ffi::parameter_access::{ParameterAccess, ParameterValue};
use acacia_animation2d::{Animator2D, Animator2DError, engine};
use acacia_core::Entity;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::checked_write::{
    read_component_with, write_component, write_component_overlay, write_component_with_status,
};
use acacia_scripting_core::script_commands::{is_deferred, overlay_read_value};

use crate::refusal::refuse_animator;

pub(crate) const ANIMATOR2D_OVERLAY: &str = "acacia.animation2d.animator2d";
pub(crate) const MISSING_ANIMATOR2D: &str = "entity has no Animator2D";

const PARAMETERS: ParameterAccess = ParameterAccess {
    animator_overlay: ANIMATOR2D_OVERLAY,
    parameter_overlay: "acacia.animation2d.animator2d.parameters",
    missing: MISSING_ANIMATOR2D,
};

/// Run `read` on `entity`'s animator. Parameter values come from
/// [`read_parameter`].
pub(crate) fn read_animator(entity: Entity, read: impl FnOnce(&Animator2D) -> StatusCode) -> StatusCode {
    read_component_with(entity, ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D, read).unwrap_or_else(|status| status)
}

/// Validate and apply a write to `entity`'s animator, queued in a deferred
/// dispatch.
pub(crate) fn write_animator<V>(
    entity: Entity,
    check: impl FnOnce(&Animator2D) -> Result<V, Animator2DError>,
    apply: impl Fn(&mut Animator2D, V) + Send + Sync + 'static,
) -> StatusCode
where
    V: Clone + Send + Sync + 'static,
{
    if is_deferred()
        && let Err(status) = show_noted_parameters(entity)
    {
        return status;
    }
    write_component_with_status(
        entity,
        ANIMATOR2D_OVERLAY,
        MISSING_ANIMATOR2D,
        check,
        apply,
        refuse_animator,
    )
}

/// Show the rest of a deferred dispatch a change to `entity`'s animator that
/// the caller queues itself.
pub(crate) fn show_animator_change<T>(
    entity: Entity,
    apply: impl FnOnce(&mut Animator2D) -> T,
) -> Result<T, StatusCode> {
    show_noted_parameters(entity)?;
    write_component_overlay(entity, ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D, apply)
}

pub(crate) fn read_parameter<T>(
    entity: Entity,
    name: AnimationParameterName,
    pick: fn(ParameterValue) -> Option<T>,
    current: fn(&Animator2D, AnimationParameterName) -> Option<T>,
    unknown: &'static str,
) -> Result<T, StatusCode> {
    PARAMETERS.read(entity, name, pick, current, unknown)
}

pub(crate) fn write_parameter<V: Clone + Send + Sync + 'static>(
    entity: Entity,
    check: impl FnOnce(&Animator2D) -> Result<V, &'static str>,
    apply: impl Fn(&mut Animator2D, V) + Send + Sync + 'static,
    noted: impl FnOnce(&V) -> Option<(AnimationParameterName, ParameterValue)>,
) -> StatusCode {
    let copied = is_deferred() && overlay_read_value(entity, ANIMATOR2D_OVERLAY, |_: &Animator2D| ()).is_some();
    if copied {
        write_component(entity, ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D, check, apply)
    } else {
        PARAMETERS.write(entity, check, apply, noted)
    }
}

fn show_noted_parameters(entity: Entity) -> Result<(), StatusCode> {
    let noted = PARAMETERS.take_noted(entity);
    if noted.is_empty() {
        return Ok(());
    }
    write_component_overlay(
        entity,
        ANIMATOR2D_OVERLAY,
        MISSING_ANIMATOR2D,
        |animator: &mut Animator2D| {
            for (name, value) in noted {
                match value {
                    ParameterValue::Float(value) => engine::apply_animator_2d_set_float(animator, (name, value)),
                    ParameterValue::Bool(value) => engine::apply_animator_2d_set_bool(animator, (name, value)),
                    ParameterValue::Int(value) => engine::apply_animator_2d_set_int(animator, (name, value)),
                    ParameterValue::Vec3(_) => {}
                }
            }
        },
    )
}

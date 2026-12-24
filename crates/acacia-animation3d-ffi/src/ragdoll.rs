use super::{FfiEntity, StatusCode, set_last_error, with_world, with_world_mut};
use crate::commands::AnimationCommand;
use acacia_animation3d::Animator3D;
use acacia_animation3d::engine;
use acacia_animation3d::ragdoll::{RagdollControl, RagdollMapping, RagdollPhase, RagdollTransitionError};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_ffi::domain_commands::push_domain_command;

fn error(status: StatusCode, message: impl AsRef<str>) -> StatusCode {
    set_last_error(message.as_ref());
    status
}

fn transition_error(refused: RagdollTransitionError) -> StatusCode {
    let status = match refused {
        RagdollTransitionError::MissingAnimator | RagdollTransitionError::MissingMapping => {
            StatusCode::ComponentNotFound
        }
        RagdollTransitionError::UpdateMode | RagdollTransitionError::Duration => StatusCode::InvalidArgument,
    };
    error(status, refused.to_string())
}

fn alive(world: &World, entity: Entity) -> Result<(), StatusCode> {
    if world.is_alive(entity) {
        Ok(())
    } else {
        Err(error(StatusCode::EntityDead, "ragdoll controller is not alive"))
    }
}

fn controller(world: &World, entity: Entity, require_fixed: bool) -> Result<(), StatusCode> {
    alive(world, entity)?;
    let animator = world.get_component::<Animator3D>(entity);
    engine::ragdoll::check_animator(animator.as_deref(), require_fixed).map_err(transition_error)
}

pub(crate) fn transition(world: &mut World, entity: Entity, simulate: bool, seconds: f32) -> StatusCode {
    if let Err(status) = alive(world, entity) {
        return status;
    }
    let checked = engine::ragdoll::check_transition(
        world.get_component::<Animator3D>(entity).as_deref(),
        world.get_component::<RagdollMapping>(entity).as_deref(),
        seconds,
    );
    match checked {
        Ok(seconds) => {
            if let Some(mut control) = world.get_component_mut::<RagdollControl>(entity) {
                engine::ragdoll::apply_transition(&mut control, simulate, seconds);
            }
            StatusCode::Ok
        }
        Err(refused) => transition_error(refused),
    }
}

/// # Safety
/// The caller must have an active script world context.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_ragdoll_transition(
    entity: FfiEntity,
    simulate: u8,
    seconds: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if simulate > 1 || !seconds.is_finite() || seconds < 0.0 {
            return error(StatusCode::InvalidArgument, "invalid ragdoll transition or duration");
        }
        // Only `acacia-physics3d` simulates a ragdoll.
        if cfg!(not(feature = "physics3d")) {
            return error(
                StatusCode::MissingRequiredComponent,
                "ragdoll requires the acacia-physics3d package",
            );
        }
        let entity = entity.into();
        let simulate = simulate != 0;
        let result = if acacia_scripting_core::script_commands::is_deferred() {
            with_world(|world| {
                if let Err(status) = controller(world, entity, false) {
                    return status;
                }
                // A preceding update mode write in the same command buffer is
                // valid, so the whole transition is checked when commands
                // apply in script order.
                push_domain_command(AnimationCommand::TransitionRagdoll {
                    entity,
                    simulate,
                    seconds,
                });
                StatusCode::Ok
            })
        } else {
            with_world_mut(|world| transition(world, entity, simulate, seconds))
        };
        result.unwrap_or_else(|| error(StatusCode::InternalError, "no world pointer set"))
    })
}

/// # Safety
/// All three output pointers must be writable for their declared type.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_ragdoll_state(
    entity: FfiEntity,
    phase: *mut u8,
    weight: *mut f32,
    owns_root_motion: *mut u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if phase.is_null() || weight.is_null() || owns_root_motion.is_null() {
            return error(StatusCode::InvalidArgument, "null ragdoll state output pointer");
        }
        let entity: Entity = entity.into();
        let read = with_world(|world| {
            if !world.is_alive(entity) {
                return Err(error(StatusCode::EntityDead, "entity is not alive"));
            }
            engine::ragdoll::state(
                world.get_component::<RagdollMapping>(entity).as_deref(),
                world.get_component::<RagdollControl>(entity).as_deref(),
            )
            .ok_or_else(|| error(StatusCode::ComponentNotFound, "entity has no RagdollMapping"))
        });
        let state = match read {
            Some(Ok(state)) => state,
            Some(Err(status)) => return status,
            None => return error(StatusCode::InternalError, "no world pointer set"),
        };
        // SAFETY: the three outputs were checked non-null and C# passes each as one writable value.
        unsafe {
            *phase = match state.phase {
                RagdollPhase::Animated => 0,
                RagdollPhase::Entering => 1,
                RagdollPhase::Simulated => 2,
                RagdollPhase::Recovering => 3,
            };
            *weight = state.weight;
            *owns_root_motion = u8::from(state.owns_root_motion);
        }
        StatusCode::Ok
    })
}

#[cfg(test)]
#[path = "tests/ragdoll.rs"]
mod tests;

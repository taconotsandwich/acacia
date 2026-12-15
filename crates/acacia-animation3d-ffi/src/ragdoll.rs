use super::{FfiEntity, StatusCode, set_last_error, with_world, with_world_mut};
use crate::commands::AnimationCommand;
use crate::ffi_types::FfiRagdollBone;
use acacia_animation3d::components::SkeletonRef;
use acacia_animation3d::ragdoll::{RagdollBone, RagdollControl, RagdollMapping, RagdollPhase};
use acacia_animation3d::{AnimationUpdateMode, Animator3D, BoneTransform};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_ffi::domain_commands::push_domain_command;

fn error(status: StatusCode, message: impl AsRef<str>) -> StatusCode {
    set_last_error(message.as_ref());
    status
}

fn controller(world: &World, entity: Entity, require_fixed: bool) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        return Err(error(StatusCode::EntityDead, "ragdoll controller is not alive"));
    }
    let animator = world
        .get_component::<Animator3D>(entity)
        .ok_or_else(|| error(StatusCode::ComponentNotFound, "entity has no Animator3D"))?;
    if require_fixed && animator.update_mode != AnimationUpdateMode::Fixed {
        return Err(error(
            StatusCode::InvalidArgument,
            "ragdoll requires Animator3D.UpdateMode = Fixed",
        ));
    }
    Ok(())
}

fn validate_mapping(
    world: &World,
    entity: Entity,
    root: u16,
    mapping: &RagdollMapping,
    require_fixed: bool,
) -> Result<(), StatusCode> {
    controller(world, entity, require_fixed)?;
    let skeleton = world
        .get_component::<SkeletonRef>(entity)
        .and_then(|reference| reference.skeleton.get())
        .ok_or_else(|| error(StatusCode::NotReady, "ragdoll skeleton is not loaded"))?;
    mapping
        .validate(&skeleton)
        .map_err(|e| error(StatusCode::InvalidArgument, e.to_string()))?;
    if !mapping
        .bones
        .iter()
        .any(|bone| bone.bone_index == root && bone.physics_weight > 0.0)
    {
        return Err(error(
            StatusCode::InvalidArgument,
            "recovery root must name a mapped bone with nonzero weight",
        ));
    }
    if world
        .get_component::<RagdollControl>(entity)
        .is_some_and(|control| control.phase() != RagdollPhase::Animated)
    {
        return Err(error(
            StatusCode::InvalidArgument,
            "finish ragdoll recovery before replacing its bindings",
        ));
    }
    validate_bodies(world, entity, mapping)
}

#[cfg(feature = "physics3d")]
fn validate_bodies(world: &World, entity: Entity, mapping: &RagdollMapping) -> Result<(), StatusCode> {
    use acacia_core::BodyType;
    use acacia_ecs::IncludeInactive;
    use acacia_physics3d::Rigidbody3D;
    for bone in &mapping.bones {
        if bone.body == entity || !world.is_alive(bone.body) {
            return Err(error(
                StatusCode::InvalidArgument,
                "ragdoll body must be a live entity distinct from its controller",
            ));
        }
        let body = world
            .get_component::<Rigidbody3D>(bone.body)
            .ok_or_else(|| error(StatusCode::ComponentNotFound, "ragdoll body has no Rigidbody3D"))?;
        if body.body_type == BodyType::Static {
            return Err(error(StatusCode::InvalidArgument, "ragdoll cannot drive a static body"));
        }
        let mut already_bound = false;
        world.query_each::<(Entity, &RagdollMapping), IncludeInactive, ()>(|(_, (owner, existing))| {
            already_bound |= owner != entity && existing.bones.iter().any(|binding| binding.body == bone.body);
        });
        if already_bound {
            return Err(error(
                StatusCode::ReferenceOwnerMismatch,
                "rigid body is already bound to another ragdoll controller",
            ));
        }
    }
    Ok(())
}

#[cfg(not(feature = "physics3d"))]
fn validate_bodies(_: &World, _: Entity, _: &RagdollMapping) -> Result<(), StatusCode> {
    Err(error(
        StatusCode::MissingRequiredComponent,
        "ragdoll requires the acacia-physics3d package",
    ))
}

pub(crate) fn configure(world: &mut World, entity: Entity, root: u16, mapping: RagdollMapping) -> StatusCode {
    if let Err(status) = validate_mapping(world, entity, root, &mapping, true) {
        return status;
    }
    world.insert(entity, mapping);
    world.insert(entity, RagdollControl::new(root));
    StatusCode::Ok
}

pub(crate) fn transition(world: &mut World, entity: Entity, simulate: bool, seconds: f32) -> StatusCode {
    if let Err(status) = controller(world, entity, true) {
        return status;
    }
    let Some(control) = world.get_component_mut::<RagdollControl>(entity) else {
        return error(
            StatusCode::ComponentNotFound,
            "configure ragdoll bindings before requesting a transition",
        );
    };
    let result = if simulate {
        control.enter(seconds)
    } else {
        control.recover(seconds)
    };
    match result {
        Ok(()) => StatusCode::Ok,
        Err(e) => error(StatusCode::InvalidArgument, e.to_string()),
    }
}

/// # Safety
/// `bones` must reference `count` initialized records for the duration of this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_configure_ragdoll(
    entity: FfiEntity,
    root_bone: u32,
    bones: *const FfiRagdollBone,
    count: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !(1..=u16::MAX as i32).contains(&count) || root_bone > u16::MAX as u32 {
            return error(
                StatusCode::InvalidArgument,
                "invalid ragdoll root, bindings pointer or count",
            );
        }
        // SAFETY: C# passes `bones` as `count` readable bindings for this call.
        let Ok(bones) = (unsafe { acacia_scripting_core::abi::slice(bones, count) }) else {
            return error(
                StatusCode::InvalidArgument,
                "invalid ragdoll root, bindings pointer or count",
            );
        };
        let mut mapping = RagdollMapping::default();
        for bone in bones {
            let Ok(bone_index) = u16::try_from(bone.bone_index) else {
                return error(
                    StatusCode::InvalidArgument,
                    "ragdoll bone index exceeds skeleton capacity",
                );
            };
            mapping.bones.push(RagdollBone {
                bone_index,
                body: bone.body.into(),
                physics_weight: bone.physics_weight,
                body_from_bone: BoneTransform {
                    translation: glam::Vec3::new(
                        bone.offset_position.x,
                        bone.offset_position.y,
                        bone.offset_position.z,
                    ),
                    rotation: glam::Quat::from_xyzw(
                        bone.offset_rotation.x,
                        bone.offset_rotation.y,
                        bone.offset_rotation.z,
                        bone.offset_rotation.w,
                    ),
                    scale: glam::Vec3::ONE,
                },
            });
        }
        let entity = entity.into();
        let root = root_bone as u16;
        let result = if acacia_scripting_core::script_commands::is_deferred() {
            with_world(|world| {
                if let Err(status) = validate_mapping(world, entity, root, &mapping, false) {
                    return status;
                }
                push_domain_command(AnimationCommand::ConfigureRagdoll { entity, root, mapping });
                StatusCode::Ok
            })
        } else {
            with_world_mut(|world| configure(world, entity, root, mapping))
        };
        result.unwrap_or_else(|| error(StatusCode::InternalError, "no world pointer set"))
    })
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
    acacia_scripting_core::abi::guard(|| {
        if simulate > 1 || !seconds.is_finite() || seconds < 0.0 {
            return error(StatusCode::InvalidArgument, "invalid ragdoll transition or duration");
        }
        let entity = entity.into();
        let simulate = simulate != 0;
        let result = if acacia_scripting_core::script_commands::is_deferred() {
            with_world(|world| {
                if let Err(status) = controller(world, entity, false) {
                    return status;
                }
                // A preceding ConfigureRagdoll in the same command buffer is valid.
                // Revalidate the binding when commands are applied in script order.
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
    acacia_scripting_core::abi::guard(|| {
        if phase.is_null() || weight.is_null() || owns_root_motion.is_null() {
            return error(StatusCode::InvalidArgument, "null ragdoll state output pointer");
        }
        acacia_scripting_core::ffi::access::read_component_or_report::<RagdollControl, _>(
            entity.into(),
            "entity has no configured ragdoll",
            |control| {
                // SAFETY: the three outputs were checked non-null and C# passes each as one writable value.
                unsafe {
                    *phase = match control.phase() {
                        RagdollPhase::Animated => 0,
                        RagdollPhase::Entering => 1,
                        RagdollPhase::Simulated => 2,
                        RagdollPhase::Recovering => 3,
                    };
                    *weight = control.weight();
                    *owns_root_motion = u8::from(control.owns_root_motion());
                }
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg(test)]
#[path = "tests/ragdoll.rs"]
mod tests;

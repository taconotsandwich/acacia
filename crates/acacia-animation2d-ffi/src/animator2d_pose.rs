//! C ABI exports for `Animator2D` slot attachment overrides, bone local/world
//! pose queries and overrides, point/bounding-box attachment queries, Spine 4.2
//! constraint overrides, and physics impulses.

use acacia_animation_core::BoneIndex;
use acacia_animation2d::skeleton::{
    BonePose2D, IKConstraintIndex, PathConstraintIndex, PhysicsConstraintIndex, RuntimeSkinTable2D, SlotIndex,
    TransformConstraintIndex,
};
use acacia_animation2d::{Animator2D, Animator2DError, engine};
use acacia_core::{Entity, NodePose2D};
use acacia_ecs::{Transform2D, WorldTransform2D};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{no_world_status, read_world};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};
use glam::Vec2;

use crate::animator2d::{ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D};
use crate::ffi_helpers::{parse_bool_byte, read_utf8_arg};

fn to_ffi_vec2(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

fn read_vec2(name: &'static str, input: In<'_, FfiVec2>) -> Result<Vec2, StatusCode> {
    let raw = required(input).map_err(|err| report(name, err))?;
    Ok(Vec2::new(raw.x, raw.y))
}

// ---------------------------------------------------------------------------
// Persistent slot attachment overrides
// ---------------------------------------------------------------------------

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `has_name == 1`
/// and `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_set_slot_attachment(
    entity: FfiEntity,
    slot: u16,
    has_name: u8,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let has_name = match parse_bool_byte(has_name, "has_name") {
            Ok(v) => v,
            Err(status) => return status,
        };
        let owned = if has_name {
            // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
            match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
                Ok(name) => Some(name.to_owned()),
                Err(status) => return status,
            }
        } else {
            None
        };
        let slot_idx = SlotIndex { value: slot };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| {
                let slot_idx = engine::check_animator_2d_slot_index(slot_idx)?;
                Ok::<_, Animator2DError>((slot_idx, owned.clone()))
            },
            |animator, (slot_idx, name)| {
                engine::apply_animator_2d_slot_attachment(animator, slot_idx, name.as_deref());
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_slot_attachment_override(entity: FfiEntity, slot: u16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let slot = SlotIndex { value: slot };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(slot),
            Animator2D::clear_slot_attachment_override,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_slot_attachment_overrides(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(()),
            |animator, ()| animator.clear_slot_attachment_overrides(),
        )
    })
}

// ---------------------------------------------------------------------------
// Bone local/world poses & overrides
// ---------------------------------------------------------------------------

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_bone_local_pose(
    entity: FfiEntity,
    bone: u16,
    out_has: Out<'_, u8>,
    out_position: Out<'_, FfiVec2>,
    out_rotation: Out<'_, f32>,
    out_scale: Out<'_, FfiVec2>,
    out_shear: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() {
            return report("out_has", ArgError::Null { len: None });
        }
        if out_position.is_null() {
            return report("out_position", ArgError::Null { len: None });
        }
        if out_rotation.is_null() {
            return report("out_rotation", ArgError::Null { len: None });
        }
        if out_scale.is_null() {
            return report("out_scale", ArgError::Null { len: None });
        }
        if out_shear.is_null() {
            return report("out_shear", ArgError::Null { len: None });
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                match engine::animator_2d_bone_local_pose(&animator, BoneIndex { value: bone }) {
                    Some(pose) => {
                        out_has.write(1);
                        out_position.write(to_ffi_vec2(pose.trs.position));
                        out_rotation.write(pose.trs.rotation);
                        out_scale.write(to_ffi_vec2(pose.trs.scale));
                        out_shear.write(to_ffi_vec2(pose.shear));
                    }
                    None => {
                        out_has.write(0);
                        out_position.write(FfiVec2 { x: 0.0, y: 0.0 });
                        out_rotation.write(0.0);
                        out_scale.write(FfiVec2 { x: 1.0, y: 1.0 });
                        out_shear.write(FfiVec2 { x: 0.0, y: 0.0 });
                    }
                }
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_bone_world_pose(
    entity: FfiEntity,
    bone: u16,
    out_has: Out<'_, u8>,
    out_position: Out<'_, FfiVec2>,
    out_rotation: Out<'_, f32>,
    out_scale: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() {
            return report("out_has", ArgError::Null { len: None });
        }
        if out_position.is_null() {
            return report("out_position", ArgError::Null { len: None });
        }
        if out_rotation.is_null() {
            return report("out_rotation", ArgError::Null { len: None });
        }
        if out_scale.is_null() {
            return report("out_scale", ArgError::Null { len: None });
        }
        let e = Entity::from(entity);
        read_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(animator) = world.get_component::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            let world_tf = world.get_component::<WorldTransform2D>(e);
            let local_tf = world.get_component::<Transform2D>(e);
            match engine::animator_2d_bone_world_pose(
                &animator,
                BoneIndex { value: bone },
                world_tf.as_deref(),
                local_tf.as_deref(),
            ) {
                Some(pose) => {
                    out_has.write(1);
                    out_position.write(to_ffi_vec2(pose.position));
                    out_rotation.write(pose.rotation);
                    out_scale.write(to_ffi_vec2(pose.scale));
                }
                None => {
                    out_has.write(0);
                    out_position.write(FfiVec2 { x: 0.0, y: 0.0 });
                    out_rotation.write(0.0);
                    out_scale.write(FfiVec2 { x: 1.0, y: 1.0 });
                }
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_bone_local_override(
    entity: FfiEntity,
    bone: u16,
    position: In<'_, FfiVec2>,
    rotation: f32,
    scale: In<'_, FfiVec2>,
    shear: In<'_, FfiVec2>,
    alpha: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let pos = match read_vec2("position", position) {
            Ok(v) => v,
            Err(status) => return status,
        };
        let sc = match read_vec2("scale", scale) {
            Ok(v) => v,
            Err(status) => return status,
        };
        let sh = match read_vec2("shear", shear) {
            Ok(v) => v,
            Err(status) => return status,
        };
        let pose = BonePose2D::new(NodePose2D::new(pos, rotation, sc), sh);
        let bone = BoneIndex { value: bone };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| {
                let bone = engine::check_animator_2d_bone_index(bone)?;
                let pose = engine::check_animator_2d_bone_pose(pose)?;
                let alpha = engine::check_animator_2d_unit_weight(alpha)?;
                Ok::<_, Animator2DError>((bone, pose, alpha))
            },
            |animator, (bone, pose, alpha)| {
                engine::apply_animator_2d_bone_local_override(animator, bone, pose, alpha);
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_bone_override(entity: FfiEntity, bone: u16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let bone = BoneIndex { value: bone };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(bone),
            Animator2D::clear_bone_override,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_bone_overrides(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(()),
            |animator, ()| animator.clear_bone_overrides(),
        )
    })
}

// ---------------------------------------------------------------------------
// Point & BoundingBox attachment queries
// ---------------------------------------------------------------------------

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_sample_point_attachment(
    entity: FfiEntity,
    slot: u16,
    out_has: Out<'_, u8>,
    out_position: Out<'_, FfiVec2>,
    out_rotation: Out<'_, f32>,
    out_scale: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() {
            return report("out_has", ArgError::Null { len: None });
        }
        if out_position.is_null() {
            return report("out_position", ArgError::Null { len: None });
        }
        if out_rotation.is_null() {
            return report("out_rotation", ArgError::Null { len: None });
        }
        if out_scale.is_null() {
            return report("out_scale", ArgError::Null { len: None });
        }
        let e = Entity::from(entity);
        read_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(animator) = world.get_component::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            let runtime_skin = world
                .get_resource::<RuntimeSkinTable2D>()
                .and_then(|table| table.get(engine::animator_2d_runtime_skin(&animator)));
            let world_tf = world.get_component::<WorldTransform2D>(e);
            let local_tf = world.get_component::<Transform2D>(e);
            match engine::animator_2d_sample_point_attachment(
                &animator,
                runtime_skin.as_deref(),
                SlotIndex { value: slot },
                world_tf.as_deref(),
                local_tf.as_deref(),
            ) {
                Some(pose) => {
                    out_has.write(1);
                    out_position.write(to_ffi_vec2(pose.position));
                    out_rotation.write(pose.rotation);
                    out_scale.write(to_ffi_vec2(pose.scale));
                }
                None => {
                    out_has.write(0);
                    out_position.write(FfiVec2 { x: 0.0, y: 0.0 });
                    out_rotation.write(0.0);
                    out_scale.write(FfiVec2 { x: 1.0, y: 1.0 });
                }
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_hit_test_bounding_box(
    entity: FfiEntity,
    world_point: In<'_, FfiVec2>,
    out_has: Out<'_, u8>,
    out_slot: Out<'_, u16>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() {
            return report("out_has", ArgError::Null { len: None });
        }
        if out_slot.is_null() {
            return report("out_slot", ArgError::Null { len: None });
        }
        let point = match read_vec2("world_point", world_point) {
            Ok(v) => v,
            Err(status) => return status,
        };
        let e = Entity::from(entity);
        read_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(animator) = world.get_component::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            let runtime_skin = world
                .get_resource::<RuntimeSkinTable2D>()
                .and_then(|table| table.get(engine::animator_2d_runtime_skin(&animator)));
            let world_tf = world.get_component::<WorldTransform2D>(e);
            let local_tf = world.get_component::<Transform2D>(e);
            match engine::animator_2d_hit_test_bounding_box(
                &animator,
                runtime_skin.as_deref(),
                point,
                world_tf.as_deref(),
                local_tf.as_deref(),
            ) {
                Some(slot) => {
                    out_has.write(1);
                    out_slot.write(slot.value);
                }
                None => {
                    out_has.write(0);
                    out_slot.write(0);
                }
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

// ---------------------------------------------------------------------------
// Spine 4.2 constraint overrides & physics impulses
// ---------------------------------------------------------------------------

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_ik_mix(
    entity: FfiEntity,
    constraint: u16,
    mix: f32,
    softness: f32,
    bend_direction: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| {
                let idx = engine::check_animator_2d_constraint_index(constraint)?;
                let bend_i8 = i8::try_from(bend_direction).map_err(|_| Animator2DError::InvalidParameter)?;
                let (mix, softness, bend) = engine::check_animator_2d_ik_params(mix, softness, bend_i8)?;
                Ok::<_, Animator2DError>((IKConstraintIndex { value: idx }, mix, softness, bend))
            },
            |animator, (constraint, mix, softness, bend)| {
                engine::apply_animator_2d_ik_mix(animator, constraint, mix, softness, bend);
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_ik_override(entity: FfiEntity, constraint: u16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let constraint = IKConstraintIndex { value: constraint };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(constraint),
            Animator2D::clear_ik_override,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_transform_constraint_mix(
    entity: FfiEntity,
    constraint: u16,
    rotate_mix: f32,
    translate_mix: In<'_, FfiVec2>,
    scale_mix: In<'_, FfiVec2>,
    shear_y_mix: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let tr = match read_vec2("translate_mix", translate_mix) {
            Ok(v) => v,
            Err(status) => return status,
        };
        let sc = match read_vec2("scale_mix", scale_mix) {
            Ok(v) => v,
            Err(status) => return status,
        };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| {
                let idx = engine::check_animator_2d_constraint_index(constraint)?;
                let rot = engine::check_animator_2d_unit_weight(rotate_mix)?;
                let tr = engine::check_animator_2d_unit_vec2(tr)?;
                let sc = engine::check_animator_2d_unit_vec2(sc)?;
                let shy = engine::check_animator_2d_unit_weight(shear_y_mix)?;
                Ok::<_, Animator2DError>((TransformConstraintIndex { value: idx }, rot, tr, sc, shy))
            },
            |animator, (constraint, rot, tr, sc, shy)| {
                engine::apply_animator_2d_transform_constraint_mix(animator, constraint, rot, tr, sc, shy);
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_transform_constraint_override(
    entity: FfiEntity,
    constraint: u16,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let constraint = TransformConstraintIndex { value: constraint };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(constraint),
            Animator2D::clear_transform_constraint_override,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_path_constraint_position(
    entity: FfiEntity,
    constraint: u16,
    position: f32,
    spacing: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| {
                let idx = engine::check_animator_2d_constraint_index(constraint)?;
                if !position.is_finite() || !spacing.is_finite() {
                    return Err(Animator2DError::InvalidParameter);
                }
                Ok::<_, Animator2DError>((PathConstraintIndex { value: idx }, position, spacing))
            },
            |animator, (constraint, position, spacing)| {
                engine::apply_animator_2d_path_constraint_position(animator, constraint, position, spacing);
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_path_constraint_mix(
    entity: FfiEntity,
    constraint: u16,
    rotate_mix: f32,
    translate_mix: In<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let tr = match read_vec2("translate_mix", translate_mix) {
            Ok(v) => v,
            Err(status) => return status,
        };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| {
                let idx = engine::check_animator_2d_constraint_index(constraint)?;
                let rot = engine::check_animator_2d_unit_weight(rotate_mix)?;
                let tr = engine::check_animator_2d_unit_vec2(tr)?;
                Ok::<_, Animator2DError>((PathConstraintIndex { value: idx }, rot, tr))
            },
            |animator, (constraint, rot, tr)| {
                engine::apply_animator_2d_path_constraint_mix(animator, constraint, rot, tr);
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_path_constraint_override(entity: FfiEntity, constraint: u16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let constraint = PathConstraintIndex { value: constraint };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(constraint),
            Animator2D::clear_path_constraint_override,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_physics_constraint_mix(
    entity: FfiEntity,
    constraint: u16,
    mix: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| {
                let idx = engine::check_animator_2d_constraint_index(constraint)?;
                let mix = engine::check_animator_2d_unit_weight(mix)?;
                Ok::<_, Animator2DError>((PhysicsConstraintIndex { value: idx }, mix))
            },
            |animator, (constraint, mix)| {
                engine::apply_animator_2d_physics_constraint_mix(animator, constraint, mix);
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_physics_constraint_override(
    entity: FfiEntity,
    constraint: u16,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let constraint = PhysicsConstraintIndex { value: constraint };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(constraint),
            Animator2D::clear_physics_constraint_override,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_physics_translate(entity: FfiEntity, delta: In<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let delta = match read_vec2("delta", delta) {
            Ok(v) => v,
            Err(status) => return status,
        };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| engine::check_finite_vec2(delta),
            engine::apply_animator_2d_physics_translate,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_physics_rotate(
    entity: FfiEntity,
    origin: In<'_, FfiVec2>,
    radians: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let origin = match read_vec2("origin", origin) {
            Ok(v) => v,
            Err(status) => return status,
        };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| {
                let origin = engine::check_finite_vec2(origin)?;
                let radians = engine::check_finite_f32(radians)?;
                Ok::<_, &'static str>((origin, radians))
            },
            |animator, (origin, radians)| engine::apply_animator_2d_physics_rotate(animator, origin, radians),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_reset_physics(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(()),
            |animator, ()| engine::apply_animator_2d_reset_physics(animator),
        )
    })
}

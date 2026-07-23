use acacia_core::{ComponentTypeId, Entity};
#[cfg(feature = "internal-core2d")]
use acacia_ecs::transform2d::LocalTransform2D;
#[cfg(feature = "internal-core3d")]
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_tween::ease::EaseKind;
use acacia_tween::pool::{LoopMode, TweenData, TweenId, TweenPool, TweenState, TweenValue};
use acacia_tween::property::TweenProperty;
use glam::{Quat, Vec3, Vec4};

/// Read the current value at the entity that maps to `property`. Returns
/// `None` if the entity is dead or missing the targeted component.
fn read_current_value(
    world: &mut World,
    entity: Entity,
    property: &TweenProperty,
) -> Option<TweenValue> {
    if !world.is_alive(entity) {
        return None;
    }
    match *property {
        TweenProperty::Position => {
            #[cfg(feature = "internal-core2d")]
            {
                if let Some(lt2d) = world.get_component::<LocalTransform2D>(entity) {
                    return Some(TweenValue {
                        vec3_val: lt2d.position.extend(0.0),
                    });
                }
            }
            #[cfg(feature = "internal-core3d")]
            {
                let lt = world.get_component::<LocalTransform3D>(entity)?;
                return Some(TweenValue {
                    vec3_val: lt.position,
                });
            }
            #[cfg(not(feature = "internal-core3d"))]
            {
                None
            }
        }
        TweenProperty::Rotation => {
            #[cfg(feature = "internal-core3d")]
            {
                let lt = world.get_component::<LocalTransform3D>(entity)?;
                return Some(TweenValue {
                    quat_val: lt.rotation,
                });
            }
            #[cfg(not(feature = "internal-core3d"))]
            {
                None
            }
        }
        TweenProperty::Scale => {
            #[cfg(feature = "internal-core2d")]
            {
                if let Some(lt2d) = world.get_component::<LocalTransform2D>(entity) {
                    return Some(TweenValue {
                        vec3_val: lt2d.scale.extend(1.0),
                    });
                }
            }
            #[cfg(feature = "internal-core3d")]
            {
                let lt = world.get_component::<LocalTransform3D>(entity)?;
                return Some(TweenValue { vec3_val: lt.scale });
            }
            #[cfg(not(feature = "internal-core3d"))]
            {
                None
            }
        }
        TweenProperty::UniformScale => {
            #[cfg(feature = "internal-core2d")]
            {
                if let Some(lt2d) = world.get_component::<LocalTransform2D>(entity) {
                    return Some(TweenValue {
                        f32_val: lt2d.scale.x,
                    });
                }
            }
            #[cfg(feature = "internal-core3d")]
            {
                let lt = world.get_component::<LocalTransform3D>(entity)?;
                return Some(TweenValue {
                    f32_val: lt.scale.x,
                });
            }
            #[cfg(not(feature = "internal-core3d"))]
            {
                None
            }
        }
        TweenProperty::Float {
            component_type,
            byte_offset,
        } => {
            let base = unsafe { world.get_component_ptr_mut_by_id(entity, component_type)? };
            let value = unsafe {
                let src = base.add(byte_offset as usize) as *const f32;
                core::ptr::read_unaligned(src)
            };
            Some(TweenValue { f32_val: value })
        }
        TweenProperty::Color {
            component_type,
            byte_offset,
        } => {
            let base = unsafe { world.get_component_ptr_mut_by_id(entity, component_type)? };
            let value = unsafe {
                let src = base.add(byte_offset as usize) as *const Vec4;
                core::ptr::read_unaligned(src)
            };
            Some(TweenValue { vec4_val: value })
        }
    }
}

/// Common creation path: validates the entity, reads its current value as
/// `value_from`, allocates a pool slot with `value_to` already set, and writes
/// the resulting [`TweenId`] into the out parameters.
fn create_tween(
    entity: FfiEntity,
    duration: f32,
    property: TweenProperty,
    value_to: TweenValue,
    out_index: *mut u32,
    out_generation: *mut u32,
) -> StatusCode {
    if out_index.is_null() || out_generation.is_null() {
        return StatusCode::InvalidArgument;
    }
    let result = with_world_mut(|world| {
        let e = Entity::from(entity);
        let Some(value_from) = read_current_value(world, e, &property) else {
            if !world.is_alive(e) {
                return StatusCode::EntityDead;
            }
            return StatusCode::ComponentNotFound;
        };
        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        let id = pool.alloc(TweenData {
            entity: e,
            property,
            value_from,
            value_to,
            elapsed: 0.0,
            duration,
            ease_fn: EaseKind::Linear.func(),
            ease_kind: EaseKind::Linear,
            loop_mode: LoopMode::Once,
            loop_count: 0,
            delay: 0.0,
            completion: u32::MAX,
            state: TweenState::Active,
        });
        if id == TweenId::INVALID {
            return StatusCode::PoolFull;
        }
        unsafe {
            core::ptr::write(out_index, id.index);
            core::ptr::write(out_generation, id.generation);
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Create a position tween. Reads the entity's current `LocalTransform3D.position`
/// as the start value.
#[no_mangle]
pub extern "C" fn acacia_tween_create_position(
    entity: FfiEntity,
    to_x: f32,
    to_y: f32,
    to_z: f32,
    duration: f32,
    out_index: *mut u32,
    out_generation: *mut u32,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::Position,
        TweenValue {
            vec3_val: Vec3::new(to_x, to_y, to_z),
        },
        out_index,
        out_generation,
    )
}

/// Create a rotation tween (slerp from current value to the given quaternion).
#[no_mangle]
pub extern "C" fn acacia_tween_create_rotation(
    entity: FfiEntity,
    to_x: f32,
    to_y: f32,
    to_z: f32,
    to_w: f32,
    duration: f32,
    out_index: *mut u32,
    out_generation: *mut u32,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::Rotation,
        TweenValue {
            quat_val: Quat::from_xyzw(to_x, to_y, to_z, to_w),
        },
        out_index,
        out_generation,
    )
}

/// Create a non-uniform scale tween targeting `LocalTransform3D.scale`.
#[no_mangle]
pub extern "C" fn acacia_tween_create_scale(
    entity: FfiEntity,
    to_x: f32,
    to_y: f32,
    to_z: f32,
    duration: f32,
    out_index: *mut u32,
    out_generation: *mut u32,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::Scale,
        TweenValue {
            vec3_val: Vec3::new(to_x, to_y, to_z),
        },
        out_index,
        out_generation,
    )
}

/// Create a uniform scale tween: scalar lerp broadcast to all three
/// components of `LocalTransform3D.scale`.
#[no_mangle]
pub extern "C" fn acacia_tween_create_uniform_scale(
    entity: FfiEntity,
    to: f32,
    duration: f32,
    out_index: *mut u32,
    out_generation: *mut u32,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::UniformScale,
        TweenValue { f32_val: to },
        out_index,
        out_generation,
    )
}

/// Create an `f32` field tween at `byte_offset` inside the component
/// identified by `component_type`.
#[no_mangle]
pub extern "C" fn acacia_tween_create_float(
    entity: FfiEntity,
    component_type: u32,
    byte_offset: u32,
    to: f32,
    duration: f32,
    out_index: *mut u32,
    out_generation: *mut u32,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::Float {
            component_type: ComponentTypeId(component_type as usize),
            byte_offset,
        },
        TweenValue { f32_val: to },
        out_index,
        out_generation,
    )
}

/// Create a `Vec4` color tween at `byte_offset` inside the component
/// identified by `component_type`.
#[no_mangle]
pub extern "C" fn acacia_tween_create_color(
    entity: FfiEntity,
    component_type: u32,
    byte_offset: u32,
    to_r: f32,
    to_g: f32,
    to_b: f32,
    to_a: f32,
    duration: f32,
    out_index: *mut u32,
    out_generation: *mut u32,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::Color {
            component_type: ComponentTypeId(component_type as usize),
            byte_offset,
        },
        TweenValue {
            vec4_val: Vec4::new(to_r, to_g, to_b, to_a),
        },
        out_index,
        out_generation,
    )
}

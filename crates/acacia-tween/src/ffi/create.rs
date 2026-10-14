use crate::ease::EaseKind;
use crate::pool::{LoopMode, TweenData, TweenId, TweenPool, TweenState, TweenValue};
use crate::property::{TweenProperty, read_current_value};
use acacia_core::{ComponentTypeId, Entity};
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::{Quat, Vec3, Vec4};

/// Common creation path: validates the entity, reads its current value as
/// `value_from`, allocates a pool slot with `value_to` already set, and writes
/// the resulting [`TweenId`] into the out parameters.
fn create_tween(
    entity: FfiEntity,
    duration: f32,
    property: TweenProperty,
    value_to: TweenValue,
    out_index: Out<'_, u32>,
    out_generation: Out<'_, u32>,
) -> StatusCode {
    if out_index.is_null() {
        return report("out_index", ArgError::Null { len: None });
    }
    if out_generation.is_null() {
        return report("out_generation", ArgError::Null { len: None });
    }
    if !duration.is_finite() || duration < 0.0 {
        return StatusCode::InvalidArgument;
    }
    let Some(value_to) = value_to.validated() else {
        return StatusCode::InvalidArgument;
    };
    let result = with_world_mut(|world| {
        let e = Entity::from(entity);
        let Some(value_from) = read_current_value(world, e, &property) else {
            if !world.is_alive(e) {
                return StatusCode::EntityDead;
            }
            return StatusCode::ComponentNotFound;
        };
        let Some(value_from) = value_from.validated() else {
            return StatusCode::InvalidArgument;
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
        out_index.write(id.index);
        out_generation.write(id.generation);
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Create a position tween. Reads the entity's current `LocalTransform3D.position`
/// as the start value.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_create_position(
    entity: FfiEntity,
    to_x: f32,
    to_y: f32,
    to_z: f32,
    duration: f32,
    out_index: Out<'_, u32>,
    out_generation: Out<'_, u32>,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::Position,
        TweenValue::Vec3(Vec3::new(to_x, to_y, to_z)),
        out_index,
        out_generation,
    )
}

/// Create a rotation tween (slerp from current value to the given quaternion).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_create_rotation(
    entity: FfiEntity,
    to_x: f32,
    to_y: f32,
    to_z: f32,
    to_w: f32,
    duration: f32,
    out_index: Out<'_, u32>,
    out_generation: Out<'_, u32>,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::Rotation,
        TweenValue::Quat(Quat::from_xyzw(to_x, to_y, to_z, to_w)),
        out_index,
        out_generation,
    )
}

/// Create a non-uniform scale tween targeting `LocalTransform3D.scale`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_create_scale(
    entity: FfiEntity,
    to_x: f32,
    to_y: f32,
    to_z: f32,
    duration: f32,
    out_index: Out<'_, u32>,
    out_generation: Out<'_, u32>,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::Scale,
        TweenValue::Vec3(Vec3::new(to_x, to_y, to_z)),
        out_index,
        out_generation,
    )
}

/// Create a uniform scale tween: scalar lerp broadcast to all three
/// components of `LocalTransform3D.scale`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_create_uniform_scale(
    entity: FfiEntity,
    to: f32,
    duration: f32,
    out_index: Out<'_, u32>,
    out_generation: Out<'_, u32>,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::UniformScale,
        TweenValue::F32(to),
        out_index,
        out_generation,
    )
}

/// Create an `f32` field tween at `byte_offset` inside the component
/// identified by `component_type`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_create_float(
    entity: FfiEntity,
    component_type: u32,
    byte_offset: u32,
    to: f32,
    duration: f32,
    out_index: Out<'_, u32>,
    out_generation: Out<'_, u32>,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::Float {
            component_type: ComponentTypeId(component_type as usize),
            byte_offset,
        },
        TweenValue::F32(to),
        out_index,
        out_generation,
    )
}

/// Create a `Vec4` color tween at `byte_offset` inside the component
/// identified by `component_type`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_create_color(
    entity: FfiEntity,
    component_type: u32,
    byte_offset: u32,
    to_r: f32,
    to_g: f32,
    to_b: f32,
    to_a: f32,
    duration: f32,
    out_index: Out<'_, u32>,
    out_generation: Out<'_, u32>,
) -> StatusCode {
    create_tween(
        entity,
        duration,
        TweenProperty::Color {
            component_type: ComponentTypeId(component_type as usize),
            byte_offset,
        },
        TweenValue::Vec4(Vec4::new(to_r, to_g, to_b, to_a)),
        out_index,
        out_generation,
    )
}

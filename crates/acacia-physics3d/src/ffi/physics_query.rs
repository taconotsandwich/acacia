use crate::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
use crate::{PhysicsConfig3D, PhysicsHit3D};
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiVec3, StatusCode};
use glam::{Quat, Vec3};

/// FFI-safe physics query descriptor.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiPhysicsQuery {
    pub layer_mask: u32,
    pub trigger_mode: u8,
    pub hit_backfaces: u8,
    pub has_ignore: u8,
    pub reserved: u8,
    pub ignore_entity: u64,
}

/// FFI-safe raycast hit result.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiRaycastHit {
    pub point: FfiVec3,
    pub normal: FfiVec3,
    pub distance: f32,
    pub entity: u64,
}

fn invalid_query<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn vec3_from_ffi_checked(value: FfiVec3, name: &str) -> Result<Vec3, StatusCode> {
    if !value.x.is_finite() || !value.y.is_finite() || !value.z.is_finite() {
        return invalid_query(&format!("{name} must contain only finite values"));
    }
    Ok(Vec3::new(value.x, value.y, value.z))
}

fn nonzero_vec3_from_ffi_checked(value: FfiVec3, name: &str) -> Result<Vec3, StatusCode> {
    let value = vec3_from_ffi_checked(value, name)?;
    let length_squared = value.length_squared();
    if !length_squared.is_finite() || length_squared <= 0.0 {
        return invalid_query(&format!("{name} must not be the zero vector"));
    }
    Ok(value)
}

fn quat_from_ffi_checked(value: FfiQuat, name: &str) -> Result<Quat, StatusCode> {
    if !value.x.is_finite() || !value.y.is_finite() || !value.z.is_finite() || !value.w.is_finite()
    {
        return invalid_query(&format!("{name} must contain only finite values"));
    }
    let length_squared =
        value.x * value.x + value.y * value.y + value.z * value.z + value.w * value.w;
    if !length_squared.is_finite() || length_squared <= 0.0 {
        return invalid_query(&format!("{name} must not be the zero quaternion"));
    }
    Ok(Quat::from_xyzw(value.x, value.y, value.z, value.w))
}

fn require_positive(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_query(&format!("{name} must be finite and greater than zero"));
    }
    Ok(value)
}

fn require_non_negative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_query(&format!("{name} must be finite and non-negative"));
    }
    Ok(value)
}

fn require_positive_vec3(value: FfiVec3, name: &str) -> Result<Vec3, StatusCode> {
    let value = vec3_from_ffi_checked(value, name)?;
    if value.x <= 0.0 || value.y <= 0.0 || value.z <= 0.0 {
        return invalid_query(&format!("{name} components must be greater than zero"));
    }
    Ok(value)
}

fn trigger_mode_from_ffi(value: u8) -> Result<QueryTriggerMode3D, StatusCode> {
    match value {
        0 => Ok(QueryTriggerMode3D::UseGlobal),
        1 => Ok(QueryTriggerMode3D::Ignore),
        2 => Ok(QueryTriggerMode3D::Collide),
        3 => Ok(QueryTriggerMode3D::Only),
        _ => invalid_query("invalid QueryTriggerMode"),
    }
}

fn validate_query(query: FfiPhysicsQuery) -> Result<(), StatusCode> {
    trigger_mode_from_ffi(query.trigger_mode).map(|_| ())
}

fn physics_query_filter(
    world: &World,
    query: FfiPhysicsQuery,
) -> Result<PhysicsQueryFilter3D, StatusCode> {
    let queries_hit_triggers = world
        .get_resource::<PhysicsConfig3D>()
        .map(|config| config.queries_hit_triggers)
        .unwrap_or(true);

    Ok(PhysicsQueryFilter3D {
        layer_mask: query.layer_mask,
        trigger_mode: trigger_mode_from_ffi(query.trigger_mode)?,
        hit_backfaces: query.hit_backfaces != 0,
        ignore_entity: (query.has_ignore != 0).then(|| FfiEntity(query.ignore_entity).into()),
    }
    .resolve_global_triggers(queries_hit_triggers))
}

fn write_hit(out_hit: *mut FfiRaycastHit, hit: PhysicsHit3D) {
    unsafe {
        *out_hit = FfiRaycastHit {
            point: hit.point.into(),
            normal: hit.normal.into(),
            distance: hit.distance,
            entity: FfiEntity::from(hit.entity).0,
        };
    }
}

fn copy_hits_to_buf(hits: Vec<PhysicsHit3D>, out_buf: *mut FfiRaycastHit, buf_len: i32) -> i32 {
    let count = hits.len().min(buf_len as usize);
    for (i, hit) in hits.into_iter().take(count).enumerate() {
        unsafe {
            *out_buf.add(i) = FfiRaycastHit {
                point: hit.point.into(),
                normal: hit.normal.into(),
                distance: hit.distance,
                entity: FfiEntity::from(hit.entity).0,
            };
        }
    }
    count as i32
}

fn capsule_pose(point_a: FfiVec3, point_b: FfiVec3) -> (Vec3, f32, Quat) {
    let a: Vec3 = point_a.into();
    let b: Vec3 = point_b.into();
    let axis = b - a;
    let length = axis.length();
    let rotation = if length > 1e-6 {
        Quat::from_rotation_arc(Vec3::Y, axis / length)
    } else {
        Quat::IDENTITY
    };

    ((a + b) * 0.5, length * 0.5, rotation)
}

/// Get the current physics gravity vector.
///
/// # Safety
///
/// `out_gravity` must point to a valid, writable `FfiVec3`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_get_gravity(out_gravity: *mut FfiVec3) -> StatusCode {
    if out_gravity.is_null() {
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        world
            .get_resource::<PhysicsConfig3D>()
            .map(|config| config.gravity)
    }) {
        Some(Some(gravity)) => {
            // SAFETY: the caller guarantees `out_gravity` points to a valid,
            // writable `FfiVec3`; null returned above.
            unsafe { *out_gravity = gravity.into() };
            StatusCode::Ok
        }
        _ => StatusCode::InternalError,
    }
}

/// Set the current physics gravity vector.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_set_gravity(gravity: FfiVec3) -> StatusCode {
    let gravity = match vec3_from_ffi_checked(gravity, "gravity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    match with_world_mut(|world| {
        if let Some(config) = world.get_resource_mut::<PhysicsConfig3D>() {
            config.gravity = gravity;
            StatusCode::Ok
        } else {
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => StatusCode::InternalError,
    }
}

mod raycast;
pub use raycast::{acacia_physics_raycast, acacia_physics_raycast_all};

mod shapecast;
pub use shapecast::{
    acacia_physics_boxcast, acacia_physics_capsulecast, acacia_physics_spherecast,
};

mod overlap;
pub use overlap::{
    acacia_physics_overlap_box, acacia_physics_overlap_capsule, acacia_physics_overlap_sphere,
    acacia_physics_point_inside,
};

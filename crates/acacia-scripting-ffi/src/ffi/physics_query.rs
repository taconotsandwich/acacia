use acacia_ecs::World;
use acacia_physics::queries::{PhysicsQueryFilter, QueryShape, QueryTriggerMode};
use acacia_physics::{PhysicsConfig, PhysicsHit, PhysicsWorld};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiBool, FfiEntity, FfiQuat, FfiVec3, StatusCode};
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

fn trigger_mode_from_ffi(value: u8) -> Result<QueryTriggerMode, StatusCode> {
    match value {
        0 => Ok(QueryTriggerMode::UseGlobal),
        1 => Ok(QueryTriggerMode::Ignore),
        2 => Ok(QueryTriggerMode::Collide),
        3 => Ok(QueryTriggerMode::Only),
        _ => invalid_query("invalid QueryTriggerMode"),
    }
}

fn validate_query(query: FfiPhysicsQuery) -> Result<(), StatusCode> {
    trigger_mode_from_ffi(query.trigger_mode).map(|_| ())
}

fn physics_query_filter(
    world: &World,
    query: FfiPhysicsQuery,
) -> Result<PhysicsQueryFilter, StatusCode> {
    let queries_hit_triggers = world
        .get_resource::<PhysicsConfig>()
        .map(|config| config.queries_hit_triggers)
        .unwrap_or(true);

    Ok(PhysicsQueryFilter {
        layer_mask: query.layer_mask,
        trigger_mode: trigger_mode_from_ffi(query.trigger_mode)?,
        hit_backfaces: query.hit_backfaces != 0,
        ignore_entity: (query.has_ignore != 0).then(|| FfiEntity(query.ignore_entity).into()),
    }
    .resolve_global_triggers(queries_hit_triggers))
}

fn write_hit(out_hit: *mut FfiRaycastHit, hit: PhysicsHit) {
    unsafe {
        *out_hit = FfiRaycastHit {
            point: hit.point.into(),
            normal: hit.normal.into(),
            distance: hit.distance,
            entity: FfiEntity::from(hit.entity).0,
        };
    }
}

fn copy_hits_to_buf(hits: Vec<PhysicsHit>, out_buf: *mut FfiRaycastHit, buf_len: i32) -> i32 {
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

fn copy_overlaps_to_buf(
    hits: Vec<acacia_physics::OverlapHit>,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let count = hits.len().min(buf_len as usize);
    for (i, hit) in hits.into_iter().take(count).enumerate() {
        unsafe {
            *out_buf.add(i) = FfiEntity::from(hit.entity);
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
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_get_gravity(out_gravity: *mut FfiVec3) -> StatusCode {
    if out_gravity.is_null() {
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        world
            .get_resource::<PhysicsConfig>()
            .map(|config| config.gravity)
    }) {
        Some(Some(gravity)) => {
            *out_gravity = gravity.into();
            StatusCode::Ok
        }
        _ => StatusCode::InternalError,
    }
}

/// Set the current physics gravity vector.
#[no_mangle]
pub extern "C" fn acacia_physics_set_gravity(gravity: FfiVec3) -> StatusCode {
    let gravity = match vec3_from_ffi_checked(gravity, "gravity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    match with_world_mut(|world| {
        if let Some(config) = world.get_resource_mut::<PhysicsConfig>() {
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

/// Cast a ray and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
///
/// # Safety
///
/// `out_hit` must point to a valid, writable `FfiRaycastHit`, or be null (in
/// which case `FfiBool::FALSE` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_raycast(
    origin: FfiVec3,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQuery,
    out_hit: *mut FfiRaycastHit,
) -> FfiBool {
    if out_hit.is_null() {
        return FfiBool::FALSE;
    }

    let origin = match vec3_from_ffi_checked(origin, "ray origin") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec3_from_ffi_checked(direction, "ray direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query(query).is_err() {
        return FfiBool::FALSE;
    }

    let result = with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld>()?
            .raycast_query(origin, direction, max_dist, query)
    });

    if let Some(Some(hit)) = result {
        write_hit(out_hit, hit);
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Cast a ray and collect all hits into the caller-provided buffer.
///
/// Returns the number of hits written (capped at `buf_len`). If `out_buf` is
/// null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `buf_len`
/// `FfiRaycastHit` elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_raycast_all(
    origin: FfiVec3,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQuery,
    out_buf: *mut FfiRaycastHit,
    buf_len: i32,
) -> i32 {
    let origin = match vec3_from_ffi_checked(origin, "ray origin") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let direction = match nonzero_vec3_from_ffi_checked(direction, "ray direction") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query(query).is_err() {
        return 0;
    }

    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let hits = with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld>()
            .map(|pw| pw.raycast_all_query(origin, direction, max_dist, query))
    });

    match hits {
        Some(Some(hits)) => copy_hits_to_buf(hits, out_buf, buf_len),
        _ => 0,
    }
}

/// Find all entities whose colliders overlap a sphere.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `buf_len` `FfiEntity`
/// elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_overlap_sphere(
    center: FfiVec3,
    radius: f32,
    query: FfiPhysicsQuery,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let center = match vec3_from_ffi_checked(center, "sphere center") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let radius = match require_positive(radius, "sphere radius") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query(query).is_err() {
        return 0;
    }

    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let hits = with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld>()
            .map(|pw| pw.overlap_sphere_query(center, radius, query))
    });

    match hits {
        Some(Some(hits)) => copy_overlaps_to_buf(hits, out_buf, buf_len),
        _ => 0,
    }
}

/// Cast a sphere along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
///
/// # Safety
///
/// `out_hit` must point to a valid, writable `FfiRaycastHit`, or be null (in
/// which case `FfiBool::FALSE` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_spherecast(
    origin: FfiVec3,
    radius: f32,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQuery,
    out_hit: *mut FfiRaycastHit,
) -> FfiBool {
    if out_hit.is_null() {
        return FfiBool::FALSE;
    }

    let origin = match vec3_from_ffi_checked(origin, "spherecast origin") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let radius = match require_positive(radius, "spherecast radius") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec3_from_ffi_checked(direction, "spherecast direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query(query).is_err() {
        return FfiBool::FALSE;
    }

    let shape = QueryShape::Sphere { radius };
    let result = with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world.get_resource::<PhysicsWorld>()?.shapecast_query(
            &shape,
            origin,
            Quat::IDENTITY,
            direction,
            max_dist,
            query,
        )
    });

    if let Some(Some(hit)) = result {
        write_hit(out_hit, hit);
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Cast a box along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
///
/// # Safety
///
/// `out_hit` must point to a valid, writable `FfiRaycastHit`, or be null (in
/// which case `FfiBool::FALSE` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_boxcast(
    center: FfiVec3,
    half_extents: FfiVec3,
    rotation: FfiQuat,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQuery,
    out_hit: *mut FfiRaycastHit,
) -> FfiBool {
    if out_hit.is_null() {
        return FfiBool::FALSE;
    }

    let center = match vec3_from_ffi_checked(center, "boxcast center") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let half_extents = match require_positive_vec3(half_extents, "boxcast half extents") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let rotation = match quat_from_ffi_checked(rotation, "boxcast rotation") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec3_from_ffi_checked(direction, "boxcast direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query(query).is_err() {
        return FfiBool::FALSE;
    }

    let shape = QueryShape::Box { half_extents };
    let result = with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld>()?
            .shapecast_query(&shape, center, rotation, direction, max_dist, query)
    });

    if let Some(Some(hit)) = result {
        write_hit(out_hit, hit);
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Cast a capsule along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
///
/// # Safety
///
/// `out_hit` must point to a valid, writable `FfiRaycastHit`, or be null (in
/// which case `FfiBool::FALSE` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_capsulecast(
    point_a: FfiVec3,
    point_b: FfiVec3,
    radius: f32,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQuery,
    out_hit: *mut FfiRaycastHit,
) -> FfiBool {
    if out_hit.is_null() {
        return FfiBool::FALSE;
    }

    if vec3_from_ffi_checked(point_a, "capsule point A").is_err()
        || vec3_from_ffi_checked(point_b, "capsule point B").is_err()
    {
        return FfiBool::FALSE;
    }
    let radius = match require_positive(radius, "capsule radius") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec3_from_ffi_checked(direction, "capsulecast direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query(query).is_err() {
        return FfiBool::FALSE;
    }

    let (center, half_height, rotation) = capsule_pose(point_a, point_b);
    let shape = QueryShape::Capsule {
        half_height,
        radius,
    };
    let result = with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld>()?
            .shapecast_query(&shape, center, rotation, direction, max_dist, query)
    });

    if let Some(Some(hit)) = result {
        write_hit(out_hit, hit);
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Find all entities whose colliders overlap a box.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `buf_len` `FfiEntity`
/// elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_overlap_box(
    center: FfiVec3,
    half_extents: FfiVec3,
    rotation: FfiQuat,
    query: FfiPhysicsQuery,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let center = match vec3_from_ffi_checked(center, "box center") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let half_extents = match require_positive_vec3(half_extents, "box half extents") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let rotation = match quat_from_ffi_checked(rotation, "box rotation") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query(query).is_err() {
        return 0;
    }

    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let hits = with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld>()
            .map(|pw| pw.overlap_box_query(center, half_extents, rotation, query))
    });

    match hits {
        Some(Some(hits)) => copy_overlaps_to_buf(hits, out_buf, buf_len),
        _ => 0,
    }
}

/// Find all entities whose colliders overlap a capsule defined by two
/// endpoints and a radius.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `buf_len` `FfiEntity`
/// elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_overlap_capsule(
    point_a: FfiVec3,
    point_b: FfiVec3,
    radius: f32,
    query: FfiPhysicsQuery,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    if vec3_from_ffi_checked(point_a, "capsule point A").is_err()
        || vec3_from_ffi_checked(point_b, "capsule point B").is_err()
    {
        return 0;
    }
    let radius = match require_positive(radius, "capsule radius") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query(query).is_err() {
        return 0;
    }

    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let (center, half_height, rotation) = capsule_pose(point_a, point_b);
    let hits = with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld>()
            .map(|pw| pw.overlap_capsule_query(center, half_height, radius, rotation, query))
    });

    match hits {
        Some(Some(hits)) => copy_overlaps_to_buf(hits, out_buf, buf_len),
        _ => 0,
    }
}

/// Find all entities whose colliders contain a world-space point.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `buf_len` `FfiEntity`
/// elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_point_inside(
    point: FfiVec3,
    query: FfiPhysicsQuery,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let point = match vec3_from_ffi_checked(point, "point") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query(query).is_err() {
        return 0;
    }

    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let hits = with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld>()
            .map(|pw| pw.point_inside(point, query.layer_mask))
    });

    match hits {
        Some(Some(hits)) => copy_overlaps_to_buf(hits, out_buf, buf_len),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin() -> FfiVec3 {
        FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    }

    fn direction() -> FfiVec3 {
        FfiVec3 {
            x: 0.0,
            y: -1.0,
            z: 0.0,
        }
    }

    fn rotation() -> FfiQuat {
        Quat::IDENTITY.into()
    }

    fn query() -> FfiPhysicsQuery {
        FfiPhysicsQuery {
            layer_mask: u32::MAX,
            trigger_mode: 0,
            hit_backfaces: 0,
            has_ignore: 0,
            reserved: 0,
            ignore_entity: 0,
        }
    }

    fn last_error() -> String {
        let mut buf = vec![0u8; 256];
        let len = unsafe {
            acacia_scripting_core::error_buffer::acacia_get_last_error(
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        assert!(len > 0);
        String::from_utf8(buf[..len as usize - 1].to_vec()).unwrap()
    }

    #[test]
    fn raycast_without_physics_world_returns_false() {
        let mut hit = FfiRaycastHit {
            point: origin(),
            normal: origin(),
            distance: 0.0,
            entity: 0,
        };
        let result =
            unsafe { acacia_physics_raycast(origin(), direction(), 100.0, query(), &mut hit) };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn raycast_null_out_returns_false() {
        let result = unsafe {
            acacia_physics_raycast(origin(), direction(), 100.0, query(), std::ptr::null_mut())
        };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn invalid_query_values_set_last_error_and_return_empty() {
        let mut hit = FfiRaycastHit {
            point: origin(),
            normal: origin(),
            distance: 0.0,
            entity: 0,
        };

        acacia_scripting_core::error_buffer::acacia_clear_error();
        let mut invalid_query = query();
        invalid_query.trigger_mode = 255;
        let result = unsafe {
            acacia_physics_raycast(origin(), direction(), 100.0, invalid_query, &mut hit)
        };
        assert_eq!(result, FfiBool::FALSE);
        assert!(last_error().contains("invalid QueryTriggerMode"));

        acacia_scripting_core::error_buffer::acacia_clear_error();
        let result = unsafe {
            acacia_physics_spherecast(origin(), 0.0, direction(), 100.0, query(), &mut hit)
        };
        assert_eq!(result, FfiBool::FALSE);
        assert!(last_error().contains("spherecast radius"));

        acacia_scripting_core::error_buffer::acacia_clear_error();
        let count = unsafe {
            acacia_physics_overlap_box(
                origin(),
                FfiVec3 {
                    x: 1.0,
                    y: f32::NAN,
                    z: 1.0,
                },
                rotation(),
                query(),
                std::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(count, 0);
        assert!(last_error().contains("box half extents"));
    }

    #[test]
    fn raycast_all_without_physics_world_returns_zero() {
        let mut buf = [FfiRaycastHit {
            point: origin(),
            normal: origin(),
            distance: 0.0,
            entity: 0,
        }; 8];
        let count = unsafe {
            acacia_physics_raycast_all(
                origin(),
                direction(),
                100.0,
                query(),
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        assert_eq!(count, 0);
    }

    #[test]
    fn raycast_all_null_buf_returns_zero() {
        let count = unsafe {
            acacia_physics_raycast_all(
                origin(),
                direction(),
                100.0,
                query(),
                std::ptr::null_mut(),
                8,
            )
        };
        assert_eq!(count, 0);
    }

    #[test]
    fn overlap_sphere_without_physics_world_returns_zero() {
        let mut buf = [FfiEntity(0); 8];
        let count = unsafe {
            acacia_physics_overlap_sphere(
                origin(),
                5.0,
                query(),
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        assert_eq!(count, 0);
    }

    #[test]
    fn overlap_sphere_null_buf_returns_zero() {
        let count = unsafe {
            acacia_physics_overlap_sphere(origin(), 5.0, query(), std::ptr::null_mut(), 8)
        };
        assert_eq!(count, 0);
    }

    #[test]
    fn point_inside_without_physics_world_returns_zero() {
        let mut buf = [FfiEntity(0); 8];
        let count = unsafe {
            acacia_physics_point_inside(origin(), query(), buf.as_mut_ptr(), buf.len() as i32)
        };
        assert_eq!(count, 0);
    }

    #[test]
    fn point_inside_null_buf_returns_zero() {
        let count =
            unsafe { acacia_physics_point_inside(origin(), query(), std::ptr::null_mut(), 8) };
        assert_eq!(count, 0);
    }

    #[test]
    fn point_inside_invalid_query_sets_last_error_and_returns_zero() {
        let mut buf = [FfiEntity(0); 8];
        acacia_scripting_core::error_buffer::acacia_clear_error();
        let mut invalid_query = query();
        invalid_query.trigger_mode = 255;
        let count = unsafe {
            acacia_physics_point_inside(origin(), invalid_query, buf.as_mut_ptr(), buf.len() as i32)
        };
        assert_eq!(count, 0);
        assert!(last_error().contains("invalid QueryTriggerMode"));
    }

    #[test]
    fn point_inside_non_finite_point_sets_last_error_and_returns_zero() {
        let mut buf = [FfiEntity(0); 8];
        acacia_scripting_core::error_buffer::acacia_clear_error();
        let bad_point = FfiVec3 {
            x: f32::NAN,
            y: 0.0,
            z: 0.0,
        };
        let count = unsafe {
            acacia_physics_point_inside(bad_point, query(), buf.as_mut_ptr(), buf.len() as i32)
        };
        assert_eq!(count, 0);
        assert!(last_error().contains("point"));
    }

    #[test]
    fn ffi_raycast_hit_layout() {
        assert_eq!(std::mem::size_of::<FfiRaycastHit>(), 40);
        assert_eq!(std::mem::align_of::<FfiRaycastHit>(), 8);
    }

    #[test]
    fn ffi_physics_query_layout() {
        assert_eq!(std::mem::size_of::<FfiPhysicsQuery>(), 16);
        assert_eq!(std::mem::align_of::<FfiPhysicsQuery>(), 8);
    }

    #[test]
    fn spherecast_without_physics_world_returns_false() {
        let mut hit = FfiRaycastHit {
            point: origin(),
            normal: origin(),
            distance: 0.0,
            entity: 0,
        };
        let result = unsafe {
            acacia_physics_spherecast(origin(), 1.0, direction(), 100.0, query(), &mut hit)
        };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn spherecast_null_out_returns_false() {
        let result = unsafe {
            acacia_physics_spherecast(
                origin(),
                1.0,
                direction(),
                100.0,
                query(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn boxcast_without_physics_world_returns_false() {
        let half = FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        };
        let mut hit = FfiRaycastHit {
            point: origin(),
            normal: origin(),
            distance: 0.0,
            entity: 0,
        };
        let result = unsafe {
            acacia_physics_boxcast(
                origin(),
                half,
                rotation(),
                direction(),
                100.0,
                query(),
                &mut hit,
            )
        };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn boxcast_null_out_returns_false() {
        let half = FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        };
        let result = unsafe {
            acacia_physics_boxcast(
                origin(),
                half,
                rotation(),
                direction(),
                100.0,
                query(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(result, FfiBool::FALSE);
    }
}

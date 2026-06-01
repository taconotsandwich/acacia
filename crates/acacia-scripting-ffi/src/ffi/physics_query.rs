use acacia_ecs::World;
use acacia_physics::queries::{PhysicsQueryFilter, QueryShape, QueryTriggerMode};
use acacia_physics::{PhysicsConfig, PhysicsHit, PhysicsWorld};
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

fn trigger_mode_from_ffi(value: u8) -> QueryTriggerMode {
    match value {
        1 => QueryTriggerMode::Ignore,
        2 => QueryTriggerMode::Collide,
        3 => QueryTriggerMode::Only,
        _ => QueryTriggerMode::UseGlobal,
    }
}

fn physics_query_filter(world: &World, query: FfiPhysicsQuery) -> PhysicsQueryFilter {
    let queries_hit_triggers = world
        .get_resource::<PhysicsConfig>()
        .map(|config| config.queries_hit_triggers)
        .unwrap_or(true);

    PhysicsQueryFilter {
        layer_mask: query.layer_mask,
        trigger_mode: trigger_mode_from_ffi(query.trigger_mode),
        hit_backfaces: query.hit_backfaces != 0,
        ignore_entity: (query.has_ignore != 0).then(|| FfiEntity(query.ignore_entity).into()),
    }
    .resolve_global_triggers(queries_hit_triggers)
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
    match with_world_mut(|world| {
        if let Some(config) = world.get_resource_mut::<PhysicsConfig>() {
            config.gravity = gravity.into();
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

    let result = with_world(|world| {
        let query = physics_query_filter(world, query);
        world.get_resource::<PhysicsWorld>()?.raycast_query(
            origin.into(),
            direction.into(),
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
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let hits = with_world(|world| {
        let query = physics_query_filter(world, query);
        world
            .get_resource::<PhysicsWorld>()
            .map(|pw| pw.raycast_all_query(origin.into(), direction.into(), max_dist, query))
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
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let hits = with_world(|world| {
        let query = physics_query_filter(world, query);
        world
            .get_resource::<PhysicsWorld>()
            .map(|pw| pw.overlap_sphere_query(center.into(), radius, query))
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

    let shape = QueryShape::Sphere { radius };
    let result = with_world(|world| {
        let query = physics_query_filter(world, query);
        world.get_resource::<PhysicsWorld>()?.shapecast_query(
            &shape,
            origin.into(),
            Quat::IDENTITY,
            direction.into(),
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

    let shape = QueryShape::Box {
        half_extents: half_extents.into(),
    };
    let result = with_world(|world| {
        let query = physics_query_filter(world, query);
        world.get_resource::<PhysicsWorld>()?.shapecast_query(
            &shape,
            center.into(),
            rotation.into(),
            direction.into(),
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

    let (center, half_height, rotation) = capsule_pose(point_a, point_b);
    let shape = QueryShape::Capsule {
        half_height,
        radius,
    };
    let result = with_world(|world| {
        let query = physics_query_filter(world, query);
        world.get_resource::<PhysicsWorld>()?.shapecast_query(
            &shape,
            center,
            rotation,
            direction.into(),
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
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let hits = with_world(|world| {
        let query = physics_query_filter(world, query);
        world.get_resource::<PhysicsWorld>().map(|pw| {
            pw.overlap_box_query(center.into(), half_extents.into(), rotation.into(), query)
        })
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
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let (center, half_height, rotation) = capsule_pose(point_a, point_b);
    let hits = with_world(|world| {
        let query = physics_query_filter(world, query);
        world
            .get_resource::<PhysicsWorld>()
            .map(|pw| pw.overlap_capsule_query(center, half_height, radius, rotation, query))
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

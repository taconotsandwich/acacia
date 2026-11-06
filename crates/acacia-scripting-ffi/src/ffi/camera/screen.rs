use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

/// Build the world-space ray through a screen point (pixels, top-left origin):
/// the origin lies on the near plane and the direction is normalized, pointing
/// into the scene. Near and far are told apart by their distance to the camera
/// position instead of assuming which clip depth maps to the near plane, so the
/// ray stays correct under a reversed depth range.
fn pixel_ray(
    cam: &acacia_render3d::Camera3D,
    gt: &acacia_ecs::GlobalTransform3D,
    screen_x: f32,
    screen_y: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> Result<(glam::Vec3, glam::Vec3), &'static str> {
    let ndc_x = screen_x / viewport_w * 2.0 - 1.0;
    let ndc_y = 1.0 - screen_y / viewport_h * 2.0;

    let vp = cam.projection_matrix() * cam.view_matrix(gt);
    if vp.determinant().abs() < 1e-10 {
        return Err("view-projection matrix is not invertible");
    }
    let inv_vp = vp.inverse();

    let near_h = inv_vp * glam::Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
    let far_h = inv_vp * glam::Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
    if near_h.w.abs() < 1e-6 || far_h.w.abs() < 1e-6 {
        return Err("degenerate projection");
    }
    let a = near_h.truncate() / near_h.w;
    let b = far_h.truncate() / far_h.w;

    let (origin, toward) = if a.distance_squared(gt.position) <= b.distance_squared(gt.position) {
        (a, b)
    } else {
        (b, a)
    };
    match (toward - origin).try_normalize() {
        Some(dir) => Ok((origin, dir)),
        None => Err("degenerate picking ray"),
    }
}

/// Project a world-space point to screen coordinates (pixels, top-left origin).
/// The result's `z` is the view-space depth in world units: the distance along
/// the camera's forward axis, positive in front of the camera. Mirrors the `z`
/// that `acacia_camera3d_screen_to_world` accepts, so the two round-trip.
///
/// # Safety
///
/// `world_point` must point to a valid, readable `FfiVec3`.
/// `out` must point to a valid, writable `FfiVec3`. Neither must be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera3d_world_to_screen(
    entity: FfiEntity,
    world_point: *const FfiVec3,
    viewport_w: f32,
    viewport_h: f32,
    out: *mut FfiVec3,
) -> StatusCode {
    if world_point.is_null() || out.is_null() {
        set_last_error("null pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let cam = match world.get_component::<acacia_render3d::Camera3D>(e) {
            Some(c) => c.clone(),
            None => {
                set_last_error("component has no Camera3D");
                return StatusCode::ComponentNotFound;
            }
        };
        let gt = match world.get_component::<acacia_ecs::GlobalTransform3D>(e) {
            Some(t) => *t,
            None => {
                set_last_error("entity has no GlobalTransform3D");
                return StatusCode::ComponentNotFound;
            }
        };

        let wp: glam::Vec3 = unsafe { (*world_point).into() };
        let view = cam.view_matrix(&gt);
        let proj = cam.projection_matrix();
        let vp = proj * view;
        let clip = vp * glam::Vec4::new(wp.x, wp.y, wp.z, 1.0);

        if clip.w.abs() < 1e-6 {
            set_last_error("point is at camera position");
            return StatusCode::InvalidArgument;
        }

        let ndc = glam::Vec3::new(clip.x / clip.w, clip.y / clip.w, clip.z / clip.w);
        let screen_x = (ndc.x + 1.0) * 0.5 * viewport_w;
        let screen_y = (1.0 - ndc.y) * 0.5 * viewport_h;
        let forward = gt.rotation * glam::Vec3::Z;
        let depth = (wp - gt.position).dot(forward);

        unsafe {
            *out = FfiVec3 {
                x: screen_x,
                y: screen_y,
                z: depth,
            }
        };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Unproject a screen-space point (pixels, top-left origin) to world
/// coordinates. `screen_point.z` is the view-space depth in world units: the
/// returned point lies on the ray through the pixel, at that distance along the
/// camera's forward axis (`z = 0` is the camera plane). Round-trips with
/// `acacia_camera3d_world_to_screen`.
///
/// # Safety
///
/// `screen_point` must point to a valid, readable `FfiVec3`.
/// `out` must point to a valid, writable `FfiVec3`. Neither must be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera3d_screen_to_world(
    entity: FfiEntity,
    screen_point: *const FfiVec3,
    viewport_w: f32,
    viewport_h: f32,
    out: *mut FfiVec3,
) -> StatusCode {
    if screen_point.is_null() || out.is_null() {
        set_last_error("null pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let cam = match world.get_component::<acacia_render3d::Camera3D>(e) {
            Some(c) => c.clone(),
            None => {
                set_last_error("component has no Camera3D");
                return StatusCode::ComponentNotFound;
            }
        };
        let gt = match world.get_component::<acacia_ecs::GlobalTransform3D>(e) {
            Some(t) => *t,
            None => {
                set_last_error("entity has no GlobalTransform3D");
                return StatusCode::ComponentNotFound;
            }
        };

        let sp: glam::Vec3 = unsafe { (*screen_point).into() };
        let (origin, dir) = match pixel_ray(&cam, &gt, sp.x, sp.y, viewport_w, viewport_h) {
            Ok(ray) => ray,
            Err(msg) => {
                set_last_error(msg);
                return StatusCode::InternalError;
            }
        };

        let forward = gt.rotation * glam::Vec3::Z;
        let depth_at_origin = (origin - gt.position).dot(forward);
        let depth_rate = dir.dot(forward);
        if depth_rate.abs() < 1e-6 {
            set_last_error("picking ray is parallel to the camera plane");
            return StatusCode::InternalError;
        }
        let world_pos = origin + dir * ((sp.z - depth_at_origin) / depth_rate);

        unsafe { *out = FfiVec3::from(world_pos) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Build a world-space picking ray through a screen point (pixels, top-left
/// origin). The ray origin lies on the near plane; the direction is normalized
/// and points into the scene.
///
/// # Safety
///
/// `out_origin` and `out_direction` must point to valid, writable `FfiVec3`s.
/// Neither must be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera3d_screen_point_to_ray(
    entity: FfiEntity,
    screen_x: f32,
    screen_y: f32,
    viewport_w: f32,
    viewport_h: f32,
    out_origin: *mut FfiVec3,
    out_direction: *mut FfiVec3,
) -> StatusCode {
    if out_origin.is_null() || out_direction.is_null() {
        set_last_error("null pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let cam = match world.get_component::<acacia_render3d::Camera3D>(e) {
            Some(c) => c.clone(),
            None => {
                set_last_error("component has no Camera3D");
                return StatusCode::ComponentNotFound;
            }
        };
        let gt = match world.get_component::<acacia_ecs::GlobalTransform3D>(e) {
            Some(t) => *t,
            None => {
                set_last_error("entity has no GlobalTransform3D");
                return StatusCode::ComponentNotFound;
            }
        };

        match pixel_ray(&cam, &gt, screen_x, screen_y, viewport_w, viewport_h) {
            Ok((origin, dir)) => {
                unsafe {
                    *out_origin = FfiVec3::from(origin);
                    *out_direction = FfiVec3::from(dir);
                }
                StatusCode::Ok
            }
            Err(msg) => {
                set_last_error(msg);
                StatusCode::InternalError
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

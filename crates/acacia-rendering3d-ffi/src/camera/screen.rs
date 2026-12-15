use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};

/// Build the world-space ray through a screen point (pixels, top-left origin):
/// the origin lies on the near plane and the direction is normalized, pointing
/// into the scene. Near and far are told apart by their distance to the camera
/// position instead of assuming which clip depth maps to the near plane, so the
/// ray stays correct under a reversed depth range.
fn pixel_ray(
    cam: &acacia_render3d::Camera3D,
    gt: &acacia_ecs::WorldTransform3D,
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_world_to_screen(
    entity: FfiEntity,
    world_point: In<'_, FfiVec3>,
    viewport_w: f32,
    viewport_h: f32,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let world_point = match required(world_point) {
            Ok(point) => *point,
            Err(err) => return report("world_point", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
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
            let gt = match world.get_component::<acacia_ecs::WorldTransform3D>(e) {
                Some(t) => *t,
                None => {
                    set_last_error("entity has no WorldTransform3D");
                    return StatusCode::ComponentNotFound;
                }
            };

            let wp: glam::Vec3 = world_point.into();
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

            out.write(FfiVec3 {
                x: screen_x,
                y: screen_y,
                z: depth,
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Unproject a screen-space point (pixels, top-left origin) to world
/// coordinates. `screen_point.z` is the view-space depth in world units: the
/// returned point lies on the ray through the pixel, at that distance along the
/// camera's forward axis (`z = 0` is the camera plane). Round-trips with
/// `acacia_camera3d_world_to_screen`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_screen_to_world(
    entity: FfiEntity,
    screen_point: In<'_, FfiVec3>,
    viewport_w: f32,
    viewport_h: f32,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let screen_point = match required(screen_point) {
            Ok(point) => *point,
            Err(err) => return report("screen_point", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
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
            let gt = match world.get_component::<acacia_ecs::WorldTransform3D>(e) {
                Some(t) => *t,
                None => {
                    set_last_error("entity has no WorldTransform3D");
                    return StatusCode::ComponentNotFound;
                }
            };

            let sp: glam::Vec3 = screen_point.into();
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

            out.write(FfiVec3::from(world_pos));
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Build a world-space picking ray through a screen point (pixels, top-left
/// origin). The ray origin lies on the near plane; the direction is normalized
/// and points into the scene.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_screen_point_to_ray(
    entity: FfiEntity,
    screen_x: f32,
    screen_y: f32,
    viewport_w: f32,
    viewport_h: f32,
    out_origin: Out<'_, FfiVec3>,
    out_direction: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_origin.is_null() {
            return report("out_origin", ArgError::Null { len: None });
        }
        if out_direction.is_null() {
            return report("out_direction", ArgError::Null { len: None });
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
            let gt = match world.get_component::<acacia_ecs::WorldTransform3D>(e) {
                Some(t) => *t,
                None => {
                    set_last_error("entity has no WorldTransform3D");
                    return StatusCode::ComponentNotFound;
                }
            };

            match pixel_ray(&cam, &gt, screen_x, screen_y, viewport_w, viewport_h) {
                Ok((origin, dir)) => {
                    out_origin.write(FfiVec3::from(origin));
                    out_direction.write(FfiVec3::from(dir));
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
    })
}

use acacia_core::Vector2;
use acacia_core::engine::ToGlam;
use acacia_ffi_abi::{ArgError, In, Out, out_slice, required};
use acacia_render3d::{Camera3D, Camera3DError};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::transform3d::world::world_transform_3d;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};

fn map_camera_error(err: Camera3DError) -> StatusCode {
    set_last_error(&err.to_string());
    match err {
        Camera3DError::InvalidViewport | Camera3DError::NonFiniteInput | Camera3DError::PointAtCameraPlane => {
            StatusCode::InvalidArgument
        }
        Camera3DError::EntityDead => StatusCode::EntityDead,
        Camera3DError::MissingCamera => StatusCode::ComponentNotFound,
        _ => StatusCode::InternalError,
    }
}

fn read_camera(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Result<Camera3D, StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    let Some(live) = world.get_component::<Camera3D>(entity) else {
        set_last_error("component has no Camera3D");
        return Err(StatusCode::ComponentNotFound);
    };
    if acacia_scripting_core::script_commands::is_deferred()
        && let Some(pending) = crate::overlays::overlay_get_camera(entity)
    {
        return super::camera_from_ffi(super::component::ffi_from_pending_camera(pending));
    }
    Ok(live.clone())
}

fn read_camera_and_transform(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
) -> Result<(Camera3D, acacia_ecs::WorldTransform3D), StatusCode> {
    let cam = read_camera(world, entity)?;
    let Some(gt) = world_transform_3d(world, entity) else {
        set_last_error("entity has no WorldTransform3D");
        return Err(StatusCode::ComponentNotFound);
    };
    Ok((cam, gt))
}

/// Read the 4x4 projection matrix of a `Camera3D` as 16 column-major floats
/// (matching `System.Numerics.Matrix4x4`'s row-vector memory layout).
///
/// # Safety
/// `out_matrix` must be null or point to 16 writable `f32` elements.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera3d_get_projection_matrix(entity: FfiEntity, out_matrix: *mut f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the C ABI contract requires `out_matrix` to point to 16 writable
        // `f32` slots; `out_slice` checks null and alignment before constructing the slice.
        let out = match unsafe { out_slice(out_matrix, 16) } {
            Ok(slice) => slice,
            Err(err) => return report("out_matrix", err),
        };

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            let cam = match read_camera(world, e) {
                Ok(cam) => cam,
                Err(status) => return status,
            };
            let cols = cam.projection_matrix().to_array();
            for (slot, value) in out.iter_mut().zip(cols) {
                slot.write(value);
            }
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

/// Read the 4x4 view matrix of a `Camera3D` as 16 column-major floats
/// (matching `System.Numerics.Matrix4x4`'s row-vector memory layout).
///
/// # Safety
/// `out_matrix` must be null or point to 16 writable `f32` elements.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera3d_get_view_matrix(entity: FfiEntity, out_matrix: *mut f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the C ABI contract requires `out_matrix` to point to 16 writable
        // `f32` slots; `out_slice` checks null and alignment before constructing the slice.
        let out = match unsafe { out_slice(out_matrix, 16) } {
            Ok(slice) => slice,
            Err(err) => return report("out_matrix", err),
        };

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            let (cam, gt) = match read_camera_and_transform(world, e) {
                Ok(pair) => pair,
                Err(status) => return status,
            };
            let cols = cam.view_matrix(&gt).to_array();
            for (slot, value) in out.iter_mut().zip(cols) {
                slot.write(value);
            }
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
    acacia_ffi_abi::guard(|| {
        let world_point = match required(world_point) {
            Ok(point) => *point,
            Err(err) => return report("world_point", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            let (cam, gt) = match read_camera_and_transform(world, e) {
                Ok(pair) => pair,
                Err(status) => return status,
            };

            match cam.world_to_screen_point(&gt, world_point.into(), viewport_w, viewport_h) {
                Ok(screen) => {
                    out.write(FfiVec3::from(screen));
                    StatusCode::Ok
                }
                Err(err) => map_camera_error(err),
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
    acacia_ffi_abi::guard(|| {
        let screen_point = match required(screen_point) {
            Ok(point) => *point,
            Err(err) => return report("screen_point", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            let (cam, gt) = match read_camera_and_transform(world, e) {
                Ok(pair) => pair,
                Err(status) => return status,
            };

            match cam.screen_to_world_point(&gt, screen_point.into(), viewport_w, viewport_h) {
                Ok(world_pos) => {
                    out.write(FfiVec3::from(world_pos));
                    StatusCode::Ok
                }
                Err(err) => map_camera_error(err),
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
    acacia_ffi_abi::guard(|| {
        if out_origin.is_null() {
            return report("out_origin", ArgError::Null { len: None });
        }
        if out_direction.is_null() {
            return report("out_direction", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            let (cam, gt) = match read_camera_and_transform(world, e) {
                Ok(pair) => pair,
                Err(status) => return status,
            };

            match cam.screen_point_to_ray(&gt, Vector2::new(screen_x, screen_y), viewport_w, viewport_h) {
                Ok(ray) => {
                    out_origin.write(FfiVec3::from(ray.origin().to_glam()));
                    out_direction.write(FfiVec3::from(ray.direction().to_glam()));
                    StatusCode::Ok
                }
                Err(err) => map_camera_error(err),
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

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

/// Default perspective FoV (60 degrees) used when the real value is unavailable.
const DEFAULT_FOV: f32 = std::f32::consts::FRAC_PI_3;

/// FFI-safe camera component with flat fields (no nested enum).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCamera3D {
    pub fov: f32,
    pub aspect: f32,
    pub orthographic_size: f32,
    pub near: f32,
    pub far: f32,
    pub clear_color_r: f32,
    pub clear_color_g: f32,
    pub clear_color_b: f32,
    pub clear_color_a: f32,
    pub viewport_x: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub priority: i32,
    pub target_texture: u64,
    pub culling_mask: u32,
    pub enabled: u8,
    pub projection_type: FfiProjectionType,
    pub clear_mode: FfiCameraClearMode,
    pub render_type: FfiCameraRenderType,
}

/// FFI-safe projection type enum.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiProjectionType(pub u8);

impl FfiProjectionType {
    pub const PERSPECTIVE: Self = Self(0);
    pub const ORTHOGRAPHIC: Self = Self(1);
}

/// FFI-safe camera clear mode enum.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiCameraClearMode(pub u8);

impl FfiCameraClearMode {
    pub const SKYBOX: Self = Self(0);
    pub const SOLID_COLOR: Self = Self(1);
    pub const DEPTH_ONLY: Self = Self(2);
    pub const DONT_CLEAR: Self = Self(3);
}

/// FFI-safe camera render type enum.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiCameraRenderType(pub u8);

impl FfiCameraRenderType {
    pub const BASE: Self = Self(0);
    pub const OVERLAY: Self = Self(1);
}

impl Default for FfiCamera3D {
    fn default() -> Self {
        acacia_render::Camera3D::default().into()
    }
}

fn render_type_to_ffi(render_type: acacia_render::CameraRenderType) -> FfiCameraRenderType {
    match render_type {
        acacia_render::CameraRenderType::Base => FfiCameraRenderType::BASE,
        acacia_render::CameraRenderType::Overlay => FfiCameraRenderType::OVERLAY,
    }
}

fn invalid_camera<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn require_positive(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_camera(&format!("{name} must be finite and greater than zero"));
    }
    Ok(value)
}

fn require_unit(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return invalid_camera(&format!("{name} must be finite and in [0, 1]"));
    }
    Ok(value)
}

fn require_bool_byte(value: u8, name: &str) -> Result<bool, StatusCode> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => invalid_camera(&format!("{name} must be 0 or 1")),
    }
}

fn render_type_from_ffi(
    render_type: FfiCameraRenderType,
) -> Result<acacia_render::CameraRenderType, StatusCode> {
    match render_type {
        FfiCameraRenderType::BASE => Ok(acacia_render::CameraRenderType::Base),
        FfiCameraRenderType::OVERLAY => Ok(acacia_render::CameraRenderType::Overlay),
        _ => invalid_camera("invalid CameraRenderType"),
    }
}

fn clear_mode_to_ffi(mode: acacia_render::CameraClearMode) -> FfiCameraClearMode {
    match mode {
        acacia_render::CameraClearMode::Skybox => FfiCameraClearMode::SKYBOX,
        acacia_render::CameraClearMode::SolidColor => FfiCameraClearMode::SOLID_COLOR,
        acacia_render::CameraClearMode::DepthOnly => FfiCameraClearMode::DEPTH_ONLY,
        acacia_render::CameraClearMode::DontClear => FfiCameraClearMode::DONT_CLEAR,
    }
}

fn clear_mode_from_ffi(
    mode: FfiCameraClearMode,
) -> Result<acacia_render::CameraClearMode, StatusCode> {
    match mode {
        FfiCameraClearMode::SKYBOX => Ok(acacia_render::CameraClearMode::Skybox),
        FfiCameraClearMode::SOLID_COLOR => Ok(acacia_render::CameraClearMode::SolidColor),
        FfiCameraClearMode::DEPTH_ONLY => Ok(acacia_render::CameraClearMode::DepthOnly),
        FfiCameraClearMode::DONT_CLEAR => Ok(acacia_render::CameraClearMode::DontClear),
        _ => invalid_camera("invalid CameraClearMode"),
    }
}

fn projection_type_from_ffi(
    projection_type: FfiProjectionType,
) -> Result<FfiProjectionType, StatusCode> {
    match projection_type {
        FfiProjectionType::PERSPECTIVE => Ok(FfiProjectionType::PERSPECTIVE),
        FfiProjectionType::ORTHOGRAPHIC => Ok(FfiProjectionType::ORTHOGRAPHIC),
        _ => invalid_camera("invalid ProjectionType"),
    }
}

fn ffi_camera_from_parts(
    cam: &acacia_render::Camera3D,
    fov: f32,
    aspect: f32,
    orthographic_size: f32,
    near: f32,
    far: f32,
    projection_type: FfiProjectionType,
) -> FfiCamera3D {
    FfiCamera3D {
        fov,
        aspect,
        orthographic_size,
        near,
        far,
        clear_color_r: cam.clear_color[0],
        clear_color_g: cam.clear_color[1],
        clear_color_b: cam.clear_color[2],
        clear_color_a: cam.clear_color[3],
        viewport_x: cam.viewport.x,
        viewport_y: cam.viewport.y,
        viewport_width: cam.viewport.width,
        viewport_height: cam.viewport.height,
        priority: cam.priority,
        target_texture: cam.target_texture,
        culling_mask: cam.culling_mask,
        enabled: if cam.enabled { 1 } else { 0 },
        projection_type,
        clear_mode: clear_mode_to_ffi(cam.clear_mode),
        render_type: render_type_to_ffi(cam.render_type),
    }
}

impl From<acacia_render::Camera3D> for FfiCamera3D {
    fn from(cam: acacia_render::Camera3D) -> Self {
        match cam.projection {
            acacia_render::Projection::Perspective {
                fov_y,
                aspect,
                near,
                far,
            } => ffi_camera_from_parts(
                &cam,
                fov_y,
                aspect,
                20.0,
                near,
                far,
                FfiProjectionType::PERSPECTIVE,
            ),
            acacia_render::Projection::Orthographic {
                left,
                right,
                bottom,
                top,
                near,
                far,
            } => ffi_camera_from_parts(
                &cam,
                DEFAULT_FOV,
                ((right - left) / (top - bottom).max(1e-6)).max(1e-6),
                (top - bottom).abs().max(1e-6),
                near,
                far,
                FfiProjectionType::ORTHOGRAPHIC,
            ),
        }
    }
}

pub(crate) fn camera_from_ffi(ffi: FfiCamera3D) -> Result<acacia_render::Camera3D, StatusCode> {
    let projection_type = projection_type_from_ffi(ffi.projection_type)?;
    let clear_mode = clear_mode_from_ffi(ffi.clear_mode)?;
    let render_type = render_type_from_ffi(ffi.render_type)?;

    let aspect = require_positive(ffi.aspect, "camera aspect")?;
    let near = require_positive(ffi.near, "camera near plane")?;
    let far = require_positive(ffi.far, "camera far plane")?;
    if far <= near {
        return invalid_camera("camera far plane must be greater than near plane");
    }

    let projection = if projection_type == FfiProjectionType::ORTHOGRAPHIC {
        let height = require_positive(ffi.orthographic_size, "camera orthographic size")?;
        let width = height * aspect;
        acacia_render::Projection::Orthographic {
            left: -width * 0.5,
            right: width * 0.5,
            bottom: -height * 0.5,
            top: height * 0.5,
            near,
            far,
        }
    } else {
        let fov_y = require_positive(ffi.fov, "camera field of view")?;
        if fov_y >= std::f32::consts::PI {
            return invalid_camera("camera field of view must be less than PI radians");
        }
        acacia_render::Projection::Perspective {
            fov_y,
            aspect,
            near,
            far,
        }
    };

    let clear_color = [
        require_unit(ffi.clear_color_r, "camera clear color red")?,
        require_unit(ffi.clear_color_g, "camera clear color green")?,
        require_unit(ffi.clear_color_b, "camera clear color blue")?,
        require_unit(ffi.clear_color_a, "camera clear color alpha")?,
    ];

    let viewport_x = require_unit(ffi.viewport_x, "camera viewport x")?;
    let viewport_y = require_unit(ffi.viewport_y, "camera viewport y")?;
    let viewport_width = require_positive(ffi.viewport_width, "camera viewport width")?;
    let viewport_height = require_positive(ffi.viewport_height, "camera viewport height")?;
    if viewport_x + viewport_width > 1.0 {
        return invalid_camera("camera viewport x plus width must be <= 1");
    }
    if viewport_y + viewport_height > 1.0 {
        return invalid_camera("camera viewport y plus height must be <= 1");
    }
    let enabled = require_bool_byte(ffi.enabled, "camera enabled")?;

    Ok(acacia_render::Camera3D {
        projection,
        priority: ffi.priority,
        enabled,
        clear_mode,
        render_type,
        clear_color,
        viewport: acacia_render::CameraViewport {
            x: viewport_x,
            y: viewport_y,
            width: viewport_width,
            height: viewport_height,
        },
        culling_mask: ffi.culling_mask,
        target_texture: ffi.target_texture,
    })
}

/// Lower an `FfiCamera3D` into the core read-through overlay representation.
///
/// The three enum fields are carried as their raw `u8` so the overlay can live
/// in `acacia-scripting-core` without depending on the `-ffi`/render camera types.
fn pending_camera_from_ffi(
    ffi: FfiCamera3D,
) -> acacia_scripting_core::script_commands::PendingCamera3D {
    acacia_scripting_core::script_commands::PendingCamera3D {
        fov: ffi.fov,
        aspect: ffi.aspect,
        orthographic_size: ffi.orthographic_size,
        near: ffi.near,
        far: ffi.far,
        clear_color_r: ffi.clear_color_r,
        clear_color_g: ffi.clear_color_g,
        clear_color_b: ffi.clear_color_b,
        clear_color_a: ffi.clear_color_a,
        viewport_x: ffi.viewport_x,
        viewport_y: ffi.viewport_y,
        viewport_width: ffi.viewport_width,
        viewport_height: ffi.viewport_height,
        priority: ffi.priority,
        target_texture: ffi.target_texture,
        culling_mask: ffi.culling_mask,
        enabled: ffi.enabled,
        projection_type: ffi.projection_type.0,
        clear_mode: ffi.clear_mode.0,
        render_type: ffi.render_type.0,
    }
}

/// Reconstruct an `FfiCamera3D` from the core read-through overlay representation.
fn ffi_from_pending_camera(
    pending: acacia_scripting_core::script_commands::PendingCamera3D,
) -> FfiCamera3D {
    FfiCamera3D {
        fov: pending.fov,
        aspect: pending.aspect,
        orthographic_size: pending.orthographic_size,
        near: pending.near,
        far: pending.far,
        clear_color_r: pending.clear_color_r,
        clear_color_g: pending.clear_color_g,
        clear_color_b: pending.clear_color_b,
        clear_color_a: pending.clear_color_a,
        viewport_x: pending.viewport_x,
        viewport_y: pending.viewport_y,
        viewport_width: pending.viewport_width,
        viewport_height: pending.viewport_height,
        priority: pending.priority,
        target_texture: pending.target_texture,
        culling_mask: pending.culling_mask,
        enabled: pending.enabled,
        projection_type: FfiProjectionType(pending.projection_type),
        clear_mode: FfiCameraClearMode(pending.clear_mode),
        render_type: FfiCameraRenderType(pending.render_type),
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiCamera3D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera3d_get(
    entity: FfiEntity,
    out: *mut FfiCamera3D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<acacia_render::Camera3D>(e) {
            Some(cam) => {
                // Read-through overlay: during deferred dispatch, return this
                // script's own pending whole-camera write so it observes its own
                // writes within the same callback.
                let ffi_cam = if acacia_scripting_core::script_commands::is_deferred() {
                    acacia_scripting_core::script_commands::overlay_get_camera(e)
                        .map(ffi_from_pending_camera)
                        .unwrap_or_else(|| FfiCamera3D::from(cam.clone()))
                } else {
                    FfiCamera3D::from(cam.clone())
                };
                unsafe { *out = ffi_cam };
                StatusCode::Ok
            }
            None => {
                set_last_error("component has no Camera3D");
                StatusCode::ComponentNotFound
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

/// # Safety
///
/// `data` must point to a valid, readable `FfiCamera3D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera3d_set(
    entity: FfiEntity,
    data: *const FfiCamera3D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_cam = unsafe { *data };
    let cam = match camera_from_ffi(ffi_cam) {
        Ok(cam) => cam,
        Err(status) => return status,
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::overlay_record_camera(
            e,
            pending_camera_from_ffi(ffi_cam),
        );
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Render3dCommand::SetCamera3D {
                entity: e,
                data: ffi_cam,
            },
        );
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(e, cam);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiEntity`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera3d_get_main(out: *mut FfiEntity) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let mut best: Option<(acacia_core::Entity, i32)> = None;
        for entity in world.all_entities() {
            if let Some(cam) = world.get_component::<acacia_render::Camera3D>(entity) {
                if cam.enabled
                    && cam.render_type == acacia_render::CameraRenderType::Base
                    && best.is_none_or(|(_, p)| cam.priority > p)
                {
                    best = Some((entity, cam.priority));
                }
            }
        }
        match best {
            Some((entity, _)) => {
                unsafe { *out = FfiEntity::from(entity) };
                StatusCode::Ok
            }
            None => {
                set_last_error("no enabled camera found");
                StatusCode::ComponentNotFound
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

mod overlays;
pub use overlays::{
    acacia_camera3d_add_overlay, acacia_camera3d_clear_overlays, acacia_camera3d_get_overlay,
    acacia_camera3d_get_overlay_count, acacia_camera3d_remove_overlay,
};

mod screen;
pub use screen::{
    acacia_camera3d_screen_point_to_ray, acacia_camera3d_screen_to_world,
    acacia_camera3d_world_to_screen,
};

/// Get the camera's culling mask bitmask.
///
/// Returns `u32::MAX` (all layers visible) as default if no Camera3D component
/// is found or no world is set.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera3d_get_culling_mask(entity: FfiEntity) -> u32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return u32::MAX;
        }
        world
            .get_component::<acacia_render::Camera3D>(e)
            .map(|camera| camera.culling_mask)
            .unwrap_or(u32::MAX)
    })
    .unwrap_or(u32::MAX)
}

/// Set the camera's culling mask bitmask.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera3d_set_culling_mask(
    entity: FfiEntity,
    mask: u32,
) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            // Base the new value on this script's own pending camera write when
            // present (read-your-writes), otherwise the live component.
            let mut data = acacia_scripting_core::script_commands::overlay_get_camera(e)
                .map(ffi_from_pending_camera)
                .or_else(|| {
                    world
                        .get_component::<acacia_render::Camera3D>(e)
                        .cloned()
                        .map(FfiCamera3D::from)
                })
                .unwrap_or_default();
            data.culling_mask = mask;
            acacia_scripting_core::script_commands::overlay_record_camera(
                e,
                pending_camera_from_ffi(data),
            );
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::SetCamera3D { entity: e, data },
            );
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let mut camera = world
            .get_component::<acacia_render::Camera3D>(e)
            .cloned()
            .unwrap_or_default();
        camera.culling_mask = mask;
        world.add_component(e, camera);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
#[path = "camera/tests.rs"]
mod tests;

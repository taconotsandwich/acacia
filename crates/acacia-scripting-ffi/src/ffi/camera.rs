use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::{FfiEntity, FfiVec3};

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

fn validate_base_camera(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }

    let Some(camera) = world.get_component::<acacia_render::Camera3D>(entity) else {
        set_last_error("component has no Camera3D");
        return Err(StatusCode::ComponentNotFound);
    };

    if camera.render_type != acacia_render::CameraRenderType::Base {
        set_last_error("camera stack owner must use CameraRenderType.Base");
        return Err(StatusCode::InvalidArgument);
    }

    Ok(())
}

fn validate_overlay_camera(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("overlay entity is not alive");
        return Err(StatusCode::EntityDead);
    }

    let Some(camera) = world.get_component::<acacia_render::Camera3D>(entity) else {
        set_last_error("overlay component has no Camera3D");
        return Err(StatusCode::ComponentNotFound);
    };

    if camera.render_type != acacia_render::CameraRenderType::Overlay {
        set_last_error("overlay camera must use CameraRenderType.Overlay");
        return Err(StatusCode::InvalidArgument);
    }

    Ok(())
}

fn ensure_overlay_stack(world: &mut acacia_ecs::World) -> &mut acacia_render::CameraOverlayStack {
    if world
        .get_resource::<acacia_render::CameraOverlayStack>()
        .is_none()
    {
        world.insert_resource(acacia_render::CameraOverlayStack::default());
    }
    world.resource_mut::<acacia_render::CameraOverlayStack>()
}

/// Get the number of overlay cameras assigned to a base camera.
#[no_mangle]
pub extern "C" fn acacia_camera3d_get_overlay_count(entity: FfiEntity) -> i32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return 0;
        }
        world
            .get_resource::<acacia_render::CameraOverlayStack>()
            .map(|stack| stack.overlays(e).len() as i32)
            .unwrap_or(0)
    })
    .unwrap_or_default()
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiEntity`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_camera3d_get_overlay(
    entity: FfiEntity,
    index: i32,
    out: *mut FfiEntity,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    if index < 0 {
        set_last_error("overlay index must be non-negative");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Err(status) = validate_base_camera(world, e) {
            return status;
        }

        let Some(stack) = world.get_resource::<acacia_render::CameraOverlayStack>() else {
            set_last_error("overlay index out of range");
            return StatusCode::InvalidArgument;
        };

        let overlays = stack.overlays(e);
        let idx = index as usize;
        if idx >= overlays.len() {
            set_last_error("overlay index out of range");
            return StatusCode::InvalidArgument;
        }

        unsafe { *out = FfiEntity::from(overlays[idx]) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_camera3d_add_overlay(entity: FfiEntity, overlay: FfiEntity) -> StatusCode {
    let base = acacia_core::Entity::from(entity);
    let overlay_entity = acacia_core::Entity::from(overlay);

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            if let Err(status) = validate_base_camera(world, base) {
                return status;
            }
            if let Err(status) = validate_overlay_camera(world, overlay_entity) {
                return status;
            }
            if base == overlay_entity {
                set_last_error("base camera cannot be added to its own overlay stack");
                return StatusCode::InvalidArgument;
            }

            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::AddCameraOverlay {
                    entity: base,
                    overlay: overlay_entity,
                },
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
        if let Err(status) = validate_base_camera(world, base) {
            return status;
        }
        if let Err(status) = validate_overlay_camera(world, overlay_entity) {
            return status;
        }
        if base == overlay_entity {
            set_last_error("base camera cannot be added to its own overlay stack");
            return StatusCode::InvalidArgument;
        }

        ensure_overlay_stack(world).add_overlay(base, overlay_entity);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_camera3d_remove_overlay(
    entity: FfiEntity,
    overlay: FfiEntity,
) -> StatusCode {
    let base = acacia_core::Entity::from(entity);
    let overlay_entity = acacia_core::Entity::from(overlay);

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            if let Err(status) = validate_base_camera(world, base) {
                return status;
            }
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::RemoveCameraOverlay {
                    entity: base,
                    overlay: overlay_entity,
                },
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
        if let Err(status) = validate_base_camera(world, base) {
            return status;
        }
        ensure_overlay_stack(world).remove_overlay(base, overlay_entity);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_camera3d_clear_overlays(entity: FfiEntity) -> StatusCode {
    let base = acacia_core::Entity::from(entity);

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            if let Err(status) = validate_base_camera(world, base) {
                return status;
            }
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::ClearCameraOverlayStack { entity: base },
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
        if let Err(status) = validate_base_camera(world, base) {
            return status;
        }
        ensure_overlay_stack(world).clear(base);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Build the world-space ray through a screen point (pixels, top-left origin):
/// the origin lies on the near plane and the direction is normalized, pointing
/// into the scene. Near and far are told apart by their distance to the camera
/// position instead of assuming which clip depth maps to the near plane, so the
/// ray stays correct under a reversed depth range.
fn pixel_ray(
    cam: &acacia_render::Camera3D,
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
#[no_mangle]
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
        let cam = match world.get_component::<acacia_render::Camera3D>(e) {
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
#[no_mangle]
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
        let cam = match world.get_component::<acacia_render::Camera3D>(e) {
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

        // View-space depth is affine along the ray, so solve for the point whose
        // depth matches sp.z; this holds for both perspective and orthographic
        // projections.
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
#[no_mangle]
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
        let cam = match world.get_component::<acacia_render::Camera3D>(e) {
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
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<acacia_render::Camera3D>("Camera3D");
        world
    }

    #[test]
    fn ffi_camera_layout_matches_generated_contract() {
        assert_eq!(std::mem::size_of::<FfiCamera3D>(), 72);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, fov), 0);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, aspect), 4);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, orthographic_size), 8);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, near), 12);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, far), 16);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_color_r), 20);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_color_g), 24);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_color_b), 28);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_color_a), 32);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, viewport_x), 36);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, viewport_y), 40);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, viewport_width), 44);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, viewport_height), 48);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, priority), 52);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, target_texture), 56);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, culling_mask), 64);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, enabled), 68);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, projection_type), 69);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_mode), 70);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, render_type), 71);
    }

    #[test]
    fn camera_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let cam = FfiCamera3D {
            fov: 1.047,
            aspect: 4.0 / 3.0,
            orthographic_size: 20.0,
            near: 0.1,
            far: 1000.0,
            priority: 5,
            enabled: 1,
            projection_type: FfiProjectionType::PERSPECTIVE,
            clear_mode: FfiCameraClearMode::SOLID_COLOR,
            render_type: FfiCameraRenderType::OVERLAY,
            clear_color_r: 0.1,
            clear_color_g: 0.2,
            clear_color_b: 0.3,
            clear_color_a: 1.0,
            viewport_x: 0.25,
            viewport_y: 0.0,
            viewport_width: 0.5,
            viewport_height: 1.0,
            target_texture: 99,
            culling_mask: 0b101,
        };

        let status = unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiCamera3D::default();
        let status = unsafe { acacia_camera3d_get(entity, &mut out as *mut FfiCamera3D) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.fov, 1.047);
        assert_eq!(out.aspect, 4.0 / 3.0);
        assert_eq!(out.orthographic_size, 20.0);
        assert_eq!(out.near, 0.1);
        assert_eq!(out.far, 1000.0);
        assert_eq!(out.priority, 5);
        assert_eq!(out.enabled, 1);
        assert_eq!(out.projection_type, FfiProjectionType::PERSPECTIVE);
        assert_eq!(out.clear_mode, FfiCameraClearMode::SOLID_COLOR);
        assert_eq!(out.render_type, FfiCameraRenderType::OVERLAY);
        assert_eq!(out.clear_color_r, 0.1);
        assert_eq!(out.clear_color_g, 0.2);
        assert_eq!(out.clear_color_b, 0.3);
        assert_eq!(out.clear_color_a, 1.0);
        assert_eq!(out.viewport_x, 0.25);
        assert_eq!(out.viewport_y, 0.0);
        assert_eq!(out.viewport_width, 0.5);
        assert_eq!(out.viewport_height, 1.0);
        assert_eq!(out.target_texture, 99);
        assert_eq!(out.culling_mask, 0b101);

        clear_world_ptr();
    }

    #[test]
    fn camera_set_rejects_invalid_ffi_values() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut cam = FfiCamera3D::default();
        cam.projection_type = FfiProjectionType(255);
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.clear_mode = FfiCameraClearMode(255);
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.render_type = FfiCameraRenderType(255);
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.aspect = 0.0;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.far = cam.near;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.clear_color_a = f32::NAN;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.viewport_x = 0.75;
        cam.viewport_width = 0.5;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.enabled = 2;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn camera_get_no_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut out = FfiCamera3D::default();
        let status = unsafe { acacia_camera3d_get(entity, &mut out as *mut FfiCamera3D) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn culling_mask_accessors_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_camera3d_set_culling_mask(entity, 0b1010) };
        assert_eq!(status, StatusCode::Ok);

        let mask = unsafe { acacia_camera3d_get_culling_mask(entity) };
        assert_eq!(mask, 0b1010);

        let camera = world
            .get_component::<acacia_render::Camera3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(camera.culling_mask, 0b1010);

        clear_world_ptr();
    }

    #[test]
    fn camera_overlay_stack_round_trips() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let base = acacia_entity_create();
        let base_cam = FfiCamera3D {
            render_type: FfiCameraRenderType::BASE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(base, &base_cam) };

        let overlay = acacia_entity_create();
        let overlay_cam = FfiCamera3D {
            render_type: FfiCameraRenderType::OVERLAY,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(overlay, &overlay_cam) };

        let status = acacia_camera3d_add_overlay(base, overlay);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_camera3d_get_overlay_count(base), 1);

        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_overlay(base, 0, &mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, overlay);

        let status = acacia_camera3d_remove_overlay(base, overlay);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_camera3d_get_overlay_count(base), 0);

        clear_world_ptr();
    }

    #[test]
    fn camera_overlay_stack_rejects_non_overlay_camera() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let base = acacia_entity_create();
        let base_cam = FfiCamera3D {
            render_type: FfiCameraRenderType::BASE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(base, &base_cam) };

        let invalid_overlay = acacia_entity_create();
        unsafe { acacia_camera3d_set(invalid_overlay, &base_cam) };

        let status = acacia_camera3d_add_overlay(base, invalid_overlay);
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn camera_get_null_ptr() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_camera3d_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn camera_get_dead_entity() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out = FfiCamera3D::default();
        let status = unsafe { acacia_camera3d_get(entity, &mut out as *mut FfiCamera3D) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn camera_get_no_world() {
        clear_world_ptr();
        let mut out = FfiCamera3D::default();
        let status = unsafe { acacia_camera3d_get(FfiEntity(1), &mut out as *mut FfiCamera3D) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_main_null_ptr() {
        let status = unsafe { acacia_camera3d_get_main(std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn get_main_no_world() {
        clear_world_ptr();
        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_main(&mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_main_no_cameras() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_main(&mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn get_main_picks_highest_priority() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let e1 = acacia_entity_create();
        let cam1 = FfiCamera3D {
            fov: 1.0,
            near: 0.1,
            far: 100.0,
            priority: 1,
            enabled: 1,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(e1, &cam1) };

        let e2 = acacia_entity_create();
        let cam2 = FfiCamera3D {
            fov: 1.0,
            near: 0.1,
            far: 100.0,
            priority: 10,
            enabled: 1,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(e2, &cam2) };

        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_main(&mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, e2);

        clear_world_ptr();
    }

    #[test]
    fn get_main_skips_disabled() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let e1 = acacia_entity_create();
        let cam1 = FfiCamera3D {
            fov: 1.0,
            near: 0.1,
            far: 100.0,
            priority: 100,
            enabled: 0,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(e1, &cam1) };

        let e2 = acacia_entity_create();
        let cam2 = FfiCamera3D {
            fov: 1.0,
            near: 0.1,
            far: 100.0,
            priority: 1,
            enabled: 1,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(e2, &cam2) };

        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_main(&mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, e2);

        clear_world_ptr();
    }

    #[test]
    fn world_to_screen_null_ptrs() {
        let status = unsafe {
            acacia_camera3d_world_to_screen(
                FfiEntity(1),
                std::ptr::null(),
                800.0,
                600.0,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn world_to_screen_no_world() {
        clear_world_ptr();
        let wp = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_world_to_screen(
                FfiEntity(1),
                &wp as *const FfiVec3,
                800.0,
                600.0,
                &mut out as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn screen_to_world_null_ptrs() {
        let status = unsafe {
            acacia_camera3d_screen_to_world(
                FfiEntity(1),
                std::ptr::null(),
                800.0,
                600.0,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn screen_to_world_no_world() {
        clear_world_ptr();
        let sp = FfiVec3 {
            x: 400.0,
            y: 300.0,
            z: 0.5,
        };
        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_screen_to_world(
                FfiEntity(1),
                &sp as *const FfiVec3,
                800.0,
                600.0,
                &mut out as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }

    // --- Picking ray + world-units depth semantics ---

    fn posed_camera_world() -> World {
        let mut world = setup_world();
        world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
        world
    }

    fn posed_camera(
        world: &mut World,
        cam: FfiCamera3D,
        position: glam::Vec3,
        rotation: glam::Quat,
    ) -> FfiEntity {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, camera_from_ffi(cam).unwrap());
        world.add_component(
            e,
            acacia_ecs::GlobalTransform3D {
                position,
                rotation,
                scale: glam::Vec3::ONE,
            },
        );
        entity
    }

    fn ortho_camera(priority: i32) -> FfiCamera3D {
        FfiCamera3D {
            fov: 1.0,
            aspect: 16.0 / 9.0,
            orthographic_size: 20.0,
            near: 0.1,
            far: 1000.0,
            priority,
            enabled: 1,
            projection_type: FfiProjectionType::ORTHOGRAPHIC,
            ..Default::default()
        }
    }

    #[test]
    fn world_to_screen_z_is_view_depth_in_world_units() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let entity = posed_camera(
            &mut world,
            perspective_camera(1.0, 1),
            glam::Vec3::ZERO,
            glam::Quat::IDENTITY,
        );

        let wp = FfiVec3 {
            x: 3.0,
            y: 2.0,
            z: 20.0,
        };
        let mut screen = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_world_to_screen(
                entity,
                &wp as *const FfiVec3,
                1600.0,
                900.0,
                &mut screen as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        // Camera at the origin looking +Z: the point's view depth is its Z.
        assert!(
            (screen.z - 20.0).abs() < 1e-3,
            "z = {}, want 20.0 (view depth in world units)",
            screen.z
        );
        clear_world_ptr();
    }

    #[test]
    fn screen_to_world_round_trips_at_world_depth() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let position = glam::Vec3::new(5.0, 1.0, -2.0);
        let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let entity = posed_camera(&mut world, perspective_camera(1.0, 1), position, rotation);

        let forward = rotation * glam::Vec3::Z;
        let p = position + forward * 12.0 + glam::Vec3::Y * 1.5;

        let wp = FfiVec3 {
            x: p.x,
            y: p.y,
            z: p.z,
        };
        let mut screen = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_world_to_screen(
                entity,
                &wp as *const FfiVec3,
                1600.0,
                900.0,
                &mut screen as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        // The up-offset is perpendicular to forward, so depth is exactly 12.
        assert!(
            (screen.z - 12.0).abs() < 1e-3,
            "depth = {}, want 12.0",
            screen.z
        );

        let mut back = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_screen_to_world(
                entity,
                &screen as *const FfiVec3,
                1600.0,
                900.0,
                &mut back as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(
            (back.x - p.x).abs() < 1e-2
                && (back.y - p.y).abs() < 1e-2
                && (back.z - p.z).abs() < 1e-2,
            "round trip <{}, {}, {}> != <{}, {}, {}>",
            back.x,
            back.y,
            back.z,
            p.x,
            p.y,
            p.z
        );
        clear_world_ptr();
    }

    #[test]
    fn screen_to_world_depth_zero_is_the_camera_position() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let position = glam::Vec3::new(7.0, 4.0, 7.0);
        let entity = posed_camera(
            &mut world,
            perspective_camera(1.0, 1),
            position,
            glam::Quat::IDENTITY,
        );

        let sp = FfiVec3 {
            x: 800.0,
            y: 450.0,
            z: 0.0,
        };
        let mut back = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_screen_to_world(
                entity,
                &sp as *const FfiVec3,
                1600.0,
                900.0,
                &mut back as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        // A perspective pixel ray passes through the camera, where depth is zero.
        assert!(
            (back.x - position.x).abs() < 1e-3
                && (back.y - position.y).abs() < 1e-3
                && (back.z - position.z).abs() < 1e-3,
            "depth 0 -> <{}, {}, {}>, want the camera position",
            back.x,
            back.y,
            back.z
        );
        clear_world_ptr();
    }

    #[test]
    fn screen_point_to_ray_center_matches_camera_forward() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let entity = posed_camera(
            &mut world,
            perspective_camera(1.0, 1),
            glam::Vec3::ZERO,
            glam::Quat::IDENTITY,
        );

        let mut origin = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut dir = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_screen_point_to_ray(
                entity,
                800.0,
                450.0,
                1600.0,
                900.0,
                &mut origin as *mut FfiVec3,
                &mut dir as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(
            dir.z > 0.999 && dir.x.abs() < 1e-3 && dir.y.abs() < 1e-3,
            "center ray dir <{}, {}, {}>, want +Z",
            dir.x,
            dir.y,
            dir.z
        );
        let len = (dir.x * dir.x + dir.y * dir.y + dir.z * dir.z).sqrt();
        assert!((len - 1.0).abs() < 1e-4, "direction not normalized: {len}");
        // The origin sits on the near plane, not at the camera.
        assert!(
            (origin.z - 0.1).abs() < 1e-3 && origin.x.abs() < 1e-3 && origin.y.abs() < 1e-3,
            "origin <{}, {}, {}>, want <0, 0, 0.1>",
            origin.x,
            origin.y,
            origin.z
        );
        clear_world_ptr();
    }

    #[test]
    fn screen_point_to_ray_passes_through_projected_point() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let position = glam::Vec3::new(5.0, 1.0, -2.0);
        let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let entity = posed_camera(&mut world, perspective_camera(1.0, 1), position, rotation);

        let forward = rotation * glam::Vec3::Z;
        let right = rotation * glam::Vec3::X;
        let p = position + forward * 9.0 + right * 2.0 - glam::Vec3::Y * 1.0;

        let wp = FfiVec3 {
            x: p.x,
            y: p.y,
            z: p.z,
        };
        let mut screen = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_world_to_screen(
                entity,
                &wp as *const FfiVec3,
                1600.0,
                900.0,
                &mut screen as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut origin = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut dir = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_screen_point_to_ray(
                entity,
                screen.x,
                screen.y,
                1600.0,
                900.0,
                &mut origin as *mut FfiVec3,
                &mut dir as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let d = glam::Vec3::new(dir.x, dir.y, dir.z);
        let to_p = p - glam::Vec3::new(origin.x, origin.y, origin.z);
        assert!(to_p.dot(d) > 0.0, "projected point is behind the ray");
        let off_axis = to_p.cross(d).length() / to_p.length();
        assert!(
            off_axis < 1e-3,
            "projected point misses its pick ray by sin(angle) = {off_axis}"
        );
        clear_world_ptr();
    }

    #[test]
    fn orthographic_screen_world_round_trip() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let entity = posed_camera(
            &mut world,
            ortho_camera(1),
            glam::Vec3::ZERO,
            glam::Quat::IDENTITY,
        );

        let wp = FfiVec3 {
            x: 3.0,
            y: -2.0,
            z: 25.0,
        };
        let mut screen = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_world_to_screen(
                entity,
                &wp as *const FfiVec3,
                1600.0,
                900.0,
                &mut screen as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(
            (screen.z - 25.0).abs() < 1e-3,
            "ortho depth = {}, want 25.0",
            screen.z
        );

        let mut back = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_screen_to_world(
                entity,
                &screen as *const FfiVec3,
                1600.0,
                900.0,
                &mut back as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(
            (back.x - 3.0).abs() < 1e-2
                && (back.y + 2.0).abs() < 1e-2
                && (back.z - 25.0).abs() < 1e-2,
            "ortho round trip <{}, {}, {}> != <3, -2, 25>",
            back.x,
            back.y,
            back.z
        );

        // Orthographic pixel rays are parallel to the camera forward axis.
        let mut origin = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut dir = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_screen_point_to_ray(
                entity,
                200.0,
                100.0,
                1600.0,
                900.0,
                &mut origin as *mut FfiVec3,
                &mut dir as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(
            dir.z > 0.999,
            "ortho off-center ray dir <{}, {}, {}>, want +Z",
            dir.x,
            dir.y,
            dir.z
        );
        clear_world_ptr();
    }

    #[test]
    fn screen_point_to_ray_null_ptrs() {
        let status = unsafe {
            acacia_camera3d_screen_point_to_ray(
                FfiEntity(1),
                400.0,
                300.0,
                800.0,
                600.0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn screen_point_to_ray_no_world() {
        clear_world_ptr();
        let mut origin = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut dir = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_screen_point_to_ray(
                FfiEntity(1),
                400.0,
                300.0,
                800.0,
                600.0,
                &mut origin as *mut FfiVec3,
                &mut dir as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }

    // --- Deferred read-through overlay (read-your-writes) ---

    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
    };

    fn reset_dispatch_state() {
        clear_world_ptr();
        exit_deferred();
        end_script_overlay();
        let _ = crate::domain_commands::take_domain_commands();
    }

    fn perspective_camera(fov: f32, priority: i32) -> FfiCamera3D {
        FfiCamera3D {
            fov,
            aspect: 16.0 / 9.0,
            orthographic_size: 20.0,
            near: 0.1,
            far: 1000.0,
            priority,
            enabled: 1,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        }
    }

    fn get_cam(entity: FfiEntity) -> FfiCamera3D {
        let mut out = FfiCamera3D::default();
        let status = unsafe { acacia_camera3d_get(entity, &mut out as *mut FfiCamera3D) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    /// Read-your-writes: in deferred mode, `acacia_camera3d_set` then
    /// `acacia_camera3d_get` returns the freshly written value within the same
    /// overlay scope, while the live world stays untouched.
    #[test]
    fn deferred_read_your_writes_fov() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, camera_from_ffi(perspective_camera(0.5, 1)).unwrap());

        enter_deferred();
        begin_script_overlay();

        let status = unsafe {
            acacia_camera3d_set(entity, &perspective_camera(1.2, 1) as *const FfiCamera3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_cam(entity).fov, 1.2, "must read its own write");

        // Live component is untouched (write was only deferred + overlaid).
        let live = world
            .get_component::<acacia_render::Camera3D>(e)
            .unwrap()
            .clone();
        let live_ffi = FfiCamera3D::from(live);
        assert_eq!(live_ffi.fov, 0.5, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Field merge: `acacia_camera3d_set_culling_mask` changes only `culling_mask`
    /// and carries every other field from live, so a full getter returns the new
    /// mask while the untouched fields still match the live component.
    #[test]
    fn deferred_culling_mask_write_merges_over_live() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, camera_from_ffi(perspective_camera(0.7, 9)).unwrap());

        enter_deferred();
        begin_script_overlay();

        let status = unsafe { acacia_camera3d_set_culling_mask(entity, 0b1011) };
        assert_eq!(status, StatusCode::Ok);

        let read = get_cam(entity);
        assert_eq!(read.culling_mask, 0b1011, "changed field must read through");
        assert_eq!(read.priority, 9, "untouched priority must match live");
        assert_eq!(read.enabled, 1, "untouched enabled must match live");

        end_script_overlay();
        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Cross-script snapshot: script A's pending camera write must NOT leak into
    /// script B's overlay scope; B sees the start-of-phase snapshot.
    #[test]
    fn deferred_cross_script_camera_sees_snapshot() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, camera_from_ffi(perspective_camera(0.5, 1)).unwrap());

        enter_deferred();

        begin_script_overlay();
        let status = unsafe {
            acacia_camera3d_set(entity, &perspective_camera(1.4, 1) as *const FfiCamera3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_cam(entity).fov, 1.4, "A sees its own write");
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(
            get_cam(entity).fov,
            0.5,
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Cross-phase visibility: a deferred camera write is NOT live during the
    /// dispatch scope, but after `flush_domain_commands` the live component
    /// reflects it (the next phase observes the write). The per-script overlay is
    /// also cleared once the scope ends, so no pending write survives the flush.
    #[test]
    fn deferred_camera_write_becomes_live_after_flush() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, camera_from_ffi(perspective_camera(0.5, 1)).unwrap());

        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        let status = unsafe {
            acacia_camera3d_set(entity, &perspective_camera(1.3, 1) as *const FfiCamera3D)
        };
        assert_eq!(status, StatusCode::Ok);
        end_script_overlay();

        // Overlay cleared at scope end; live component still at the old value.
        assert!(
            acacia_scripting_core::script_commands::overlay_get_camera(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        let before = world
            .get_component::<acacia_render::Camera3D>(e)
            .unwrap()
            .clone();
        assert_eq!(
            FfiCamera3D::from(before).fov,
            0.5,
            "live world must not be mutated before flush"
        );

        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        let after = world
            .get_component::<acacia_render::Camera3D>(e)
            .unwrap()
            .clone();
        assert_eq!(
            FfiCamera3D::from(after).fov,
            1.3,
            "next phase must observe the flushed camera write"
        );

        clear_world_ptr();
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay or deferred command.
    #[test]
    fn non_deferred_camera_writes_are_immediate() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        // Deferred is OFF (editor path).

        let status = unsafe {
            acacia_camera3d_set(entity, &perspective_camera(1.1, 3) as *const FfiCamera3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_cam(entity).fov, 1.1);

        let live = world
            .get_component::<acacia_render::Camera3D>(acacia_core::Entity::from(entity))
            .unwrap()
            .clone();
        assert_eq!(
            FfiCamera3D::from(live).fov,
            1.1,
            "live world reflects write immediately"
        );
        assert!(
            crate::domain_commands::take_domain_commands().is_empty(),
            "immediate path must not defer"
        );

        clear_world_ptr();
    }
}

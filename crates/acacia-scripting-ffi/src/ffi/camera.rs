use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(test)]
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
    pub exposure_ev100: f32,
    pub exposure_compensation: f32,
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
        acacia_render3d::Camera3D::default().into()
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

fn require_finite(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() {
        return invalid_camera(&format!("{name} must be finite"));
    }
    Ok(value)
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
    cam: &acacia_render3d::Camera3D,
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
        exposure_ev100: cam.exposure.ev100,
        exposure_compensation: cam.exposure.compensation,
        priority: cam.priority,
        target_texture: cam.target_texture,
        culling_mask: cam.culling_mask,
        enabled: if cam.enabled { 1 } else { 0 },
        projection_type,
        clear_mode: clear_mode_to_ffi(cam.clear_mode),
        render_type: render_type_to_ffi(cam.render_type),
    }
}

impl From<acacia_render3d::Camera3D> for FfiCamera3D {
    fn from(cam: acacia_render3d::Camera3D) -> Self {
        match cam.projection {
            acacia_render3d::Projection::Perspective {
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
            acacia_render3d::Projection::Orthographic {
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

pub(crate) fn camera_from_ffi(ffi: FfiCamera3D) -> Result<acacia_render3d::Camera3D, StatusCode> {
    let projection_type = projection_type_from_ffi(ffi.projection_type)?;
    let clear_mode = clear_mode_from_ffi(ffi.clear_mode)?;
    let render_type = render_type_from_ffi(ffi.render_type)?;
    let exposure_ev100 = require_finite(ffi.exposure_ev100, "camera exposure EV100")?;
    let exposure_compensation =
        require_finite(ffi.exposure_compensation, "camera exposure compensation")?;

    let aspect = require_positive(ffi.aspect, "camera aspect")?;
    let near = require_positive(ffi.near, "camera near plane")?;
    let far = require_positive(ffi.far, "camera far plane")?;
    if far <= near {
        return invalid_camera("camera far plane must be greater than near plane");
    }

    let projection = if projection_type == FfiProjectionType::ORTHOGRAPHIC {
        let height = require_positive(ffi.orthographic_size, "camera orthographic size")?;
        let width = height * aspect;
        acacia_render3d::Projection::Orthographic {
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
        acacia_render3d::Projection::Perspective {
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

    Ok(acacia_render3d::Camera3D {
        projection,
        exposure: acacia_render3d::ExposureSettings {
            ev100: exposure_ev100,
            compensation: exposure_compensation,
        },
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

mod component;
pub use component::{
    acacia_camera3d_get, acacia_camera3d_get_culling_mask, acacia_camera3d_get_main,
    acacia_camera3d_set, acacia_camera3d_set_culling_mask,
};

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

#[cfg(test)]
#[path = "../tests/ffi/camera/mod.rs"]
mod tests;

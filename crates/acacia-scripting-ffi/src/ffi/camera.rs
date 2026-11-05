use acacia_render::camera::ExposureMode;
use acacia_render3d::{ExposureMetering, ExposureSettings};
#[cfg(test)]
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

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
    /// The darkest EV100 automatic exposure goes to.
    pub exposure_min_ev100: f32,
    /// The brightest EV100 automatic exposure goes to.
    pub exposure_max_ev100: f32,
    /// How fast automatic exposure follows a scene that gets brighter.
    pub exposure_dark_to_light_speed: f32,
    /// How fast automatic exposure follows a scene that gets darker.
    pub exposure_light_to_dark_speed: f32,
    /// The share of the darkest points automatic exposure leaves out, in
    /// percent.
    pub exposure_low_percent: f32,
    /// The share of the points automatic exposure averages up to, in percent.
    pub exposure_high_percent: f32,
    /// Sensor height in millimetres.
    pub lens_sensor_height: f32,
    /// Aperture as an f-number.
    pub lens_aperture: f32,
    /// Distance to the plane in focus, in metres.
    pub lens_focus_distance: f32,
    /// Aperture blade rotation in degrees.
    pub lens_blade_rotation: f32,
    /// Shutter time in seconds.
    pub shutter_time: f32,
    pub iso: f32,
    pub priority: i32,
    pub target_texture: u64,
    pub culling_mask: u32,
    pub lens_blade_count: u32,
    pub zone_layers: u32,
    pub projection_type: FfiProjectionType,
    pub clear_mode: FfiCameraClearMode,
    pub render_type: FfiCameraRenderType,
    /// The camera's own exposure mode, read only while `has_exposure_mode`
    /// is 1.
    pub exposure_mode: FfiExposureMode,
    pub environment_effects: u8,
    /// 1 when the camera chooses its exposure mode, 0 when it takes the
    /// project's default.
    pub has_exposure_mode: u8,
    pub exposure_metering: FfiExposureMetering,
    /// The effects the camera draws, as `CameraEffects` bits.
    pub effects: u8,
    /// The renderer asset's id as big-endian UUID bytes; all zero names none.
    pub renderer_id: [u8; 16],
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
    pub const SKY: Self = Self(0);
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

/// FFI-safe exposure mode enum.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiExposureMode(pub u8);

impl FfiExposureMode {
    pub const FIXED: Self = Self(0);
    pub const AUTOMATIC: Self = Self(1);
    pub const PHYSICAL: Self = Self(2);
}

/// FFI-safe exposure metering enum.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiExposureMetering(pub u8);

impl FfiExposureMetering {
    pub const AVERAGE: Self = Self(0);
    pub const CENTER_WEIGHTED: Self = Self(1);
    pub const SPOT: Self = Self(2);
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

fn exposure_mode_to_ffi(mode: ExposureMode) -> FfiExposureMode {
    match mode {
        ExposureMode::Fixed => FfiExposureMode::FIXED,
        ExposureMode::Automatic => FfiExposureMode::AUTOMATIC,
        ExposureMode::Physical => FfiExposureMode::PHYSICAL,
    }
}

fn exposure_mode_from_ffi(ffi: &FfiCamera3D) -> Result<Option<ExposureMode>, StatusCode> {
    let mode = match ffi.exposure_mode {
        FfiExposureMode::FIXED => ExposureMode::Fixed,
        FfiExposureMode::AUTOMATIC => ExposureMode::Automatic,
        FfiExposureMode::PHYSICAL => ExposureMode::Physical,
        _ => return invalid_camera("invalid ExposureMode"),
    };
    match ffi.has_exposure_mode {
        0 => Ok(None),
        1 => Ok(Some(mode)),
        _ => invalid_camera("camera has_exposure_mode must be 0 or 1"),
    }
}

fn exposure_metering_to_ffi(metering: ExposureMetering) -> FfiExposureMetering {
    match metering {
        ExposureMetering::Average => FfiExposureMetering::AVERAGE,
        ExposureMetering::CenterWeighted => FfiExposureMetering::CENTER_WEIGHTED,
        ExposureMetering::Spot => FfiExposureMetering::SPOT,
    }
}

fn exposure_metering_from_ffi(
    metering: FfiExposureMetering,
) -> Result<ExposureMetering, StatusCode> {
    match metering {
        FfiExposureMetering::AVERAGE => Ok(ExposureMetering::Average),
        FfiExposureMetering::CENTER_WEIGHTED => Ok(ExposureMetering::CenterWeighted),
        FfiExposureMetering::SPOT => Ok(ExposureMetering::Spot),
        _ => invalid_camera("invalid ExposureMetering"),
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

fn require_non_negative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_camera(&format!("{name} must be finite and not negative"));
    }
    Ok(value)
}

fn require_percent(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || !(0.0..=100.0).contains(&value) {
        return invalid_camera(&format!("{name} must be finite and in [0, 100]"));
    }
    Ok(value)
}

fn require_unit(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return invalid_camera(&format!("{name} must be finite and in [0, 1]"));
    }
    Ok(value)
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
        acacia_render::CameraClearMode::Sky => FfiCameraClearMode::SKY,
        acacia_render::CameraClearMode::SolidColor => FfiCameraClearMode::SOLID_COLOR,
        acacia_render::CameraClearMode::DepthOnly => FfiCameraClearMode::DEPTH_ONLY,
        acacia_render::CameraClearMode::DontClear => FfiCameraClearMode::DONT_CLEAR,
    }
}

fn clear_mode_from_ffi(
    mode: FfiCameraClearMode,
) -> Result<acacia_render::CameraClearMode, StatusCode> {
    match mode {
        FfiCameraClearMode::SKY => Ok(acacia_render::CameraClearMode::Sky),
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
        exposure_min_ev100: cam.exposure.min_ev100,
        exposure_max_ev100: cam.exposure.max_ev100,
        exposure_dark_to_light_speed: cam.exposure.dark_to_light_speed,
        exposure_light_to_dark_speed: cam.exposure.light_to_dark_speed,
        exposure_low_percent: cam.exposure.low_percent,
        exposure_high_percent: cam.exposure.high_percent,
        lens_sensor_height: cam.lens.sensor_height,
        lens_aperture: cam.lens.aperture,
        lens_focus_distance: cam.lens.focus_distance,
        lens_blade_rotation: cam.lens.blade_rotation,
        shutter_time: cam.shutter_time,
        iso: cam.iso,
        priority: cam.priority,
        target_texture: cam.target_texture,
        culling_mask: cam.culling_mask,
        lens_blade_count: cam.lens.blade_count,
        zone_layers: cam.zone_layers,
        projection_type,
        clear_mode: clear_mode_to_ffi(cam.clear_mode),
        render_type: render_type_to_ffi(cam.render_type),
        exposure_mode: exposure_mode_to_ffi(cam.exposure.mode.unwrap_or_default()),
        environment_effects: cam.environment_effects.bits(),
        has_exposure_mode: u8::from(cam.exposure.mode.is_some()),
        exposure_metering: exposure_metering_to_ffi(cam.exposure.metering),
        effects: cam.effects.bits(),
        renderer_id: *cam.renderer.0.uuid().as_bytes(),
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

fn lens_from_ffi(ffi: &FfiCamera3D) -> Result<acacia_render3d::CameraLens, StatusCode> {
    if ffi.lens_blade_count < 3 {
        return invalid_camera("camera lens blade count must be at least 3");
    }
    Ok(acacia_render3d::CameraLens {
        sensor_height: require_positive(ffi.lens_sensor_height, "camera lens sensor height")?,
        aperture: require_positive(ffi.lens_aperture, "camera lens aperture")?,
        focus_distance: require_positive(ffi.lens_focus_distance, "camera lens focus distance")?,
        blade_count: ffi.lens_blade_count,
        blade_rotation: require_finite(ffi.lens_blade_rotation, "camera lens blade rotation")?,
    })
}

fn exposure_from_ffi(ffi: &FfiCamera3D) -> Result<ExposureSettings, StatusCode> {
    Ok(ExposureSettings {
        mode: exposure_mode_from_ffi(ffi)?,
        ev100: require_finite(ffi.exposure_ev100, "camera exposure EV100")?,
        compensation: require_finite(ffi.exposure_compensation, "camera exposure compensation")?,
        min_ev100: require_finite(ffi.exposure_min_ev100, "camera exposure min EV100")?,
        max_ev100: require_finite(ffi.exposure_max_ev100, "camera exposure max EV100")?,
        dark_to_light_speed: require_non_negative(
            ffi.exposure_dark_to_light_speed,
            "camera exposure dark-to-light speed",
        )?,
        light_to_dark_speed: require_non_negative(
            ffi.exposure_light_to_dark_speed,
            "camera exposure light-to-dark speed",
        )?,
        metering: exposure_metering_from_ffi(ffi.exposure_metering)?,
        low_percent: require_percent(ffi.exposure_low_percent, "camera exposure low percent")?,
        high_percent: require_percent(ffi.exposure_high_percent, "camera exposure high percent")?,
    })
}

pub(crate) fn camera_from_ffi(ffi: FfiCamera3D) -> Result<acacia_render3d::Camera3D, StatusCode> {
    let projection_type = projection_type_from_ffi(ffi.projection_type)?;
    let clear_mode = clear_mode_from_ffi(ffi.clear_mode)?;
    let render_type = render_type_from_ffi(ffi.render_type)?;
    let environment_effects =
        match acacia_render::EnvironmentEffects::from_bits(ffi.environment_effects) {
            Some(effects) => effects,
            None => return invalid_camera("invalid environment effects"),
        };
    let exposure = exposure_from_ffi(&ffi)?;
    let lens = lens_from_ffi(&ffi)?;
    let Some(effects) = acacia_render3d::CameraEffects::from_bits(ffi.effects) else {
        return invalid_camera("camera effects must name only known effects");
    };
    let shutter_time = require_positive(ffi.shutter_time, "camera shutter time")?;
    let iso = require_positive(ffi.iso, "camera ISO")?;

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

    Ok(acacia_render3d::Camera3D {
        projection,
        lens,
        shutter_time,
        iso,
        exposure,
        effects,
        priority: ffi.priority,
        clear_mode,
        environment_effects,
        render_type,
        clear_color,
        viewport: acacia_render::CameraViewport {
            x: viewport_x,
            y: viewport_y,
            width: viewport_width,
            height: viewport_height,
        },
        culling_mask: ffi.culling_mask,
        zone_layers: ffi.zone_layers,
        target_texture: ffi.target_texture,
        renderer: acacia_render::Renderer3DId(acacia_core::AssetId::from_uuid(
            uuid::Uuid::from_bytes(ffi.renderer_id),
        )),
    })
}

mod cut;
pub use cut::acacia_camera3d_cut;

mod convergence;
pub use convergence::acacia_camera3d_get_convergence;

mod component;
pub use component::{
    acacia_camera3d_get, acacia_camera3d_get_culling_mask, acacia_camera3d_get_exposure_ev100,
    acacia_camera3d_get_main, acacia_camera3d_set, acacia_camera3d_set_culling_mask,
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

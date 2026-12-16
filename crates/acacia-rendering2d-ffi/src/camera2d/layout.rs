use crate::overlays::PendingCamera2D;
use crate::types::FfiCamera2D;
use acacia_core::{AssetId, Entity};
use acacia_render::AcaciaRenderer2DId;
use acacia_render2d::Camera2D;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::validation::require_unit;
use acacia_scripting_core::types::FfiEntity;

fn invalid_camera_2d(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

pub(super) fn validate_camera_2d(data: &FfiCamera2D) -> Result<(), StatusCode> {
    if !data.zoom.is_finite() || data.zoom <= 0.0 {
        return Err(invalid_camera_2d("Camera2D zoom must be finite and greater than zero"));
    }
    require_unit(data.background_color_r, "Camera2D background red")?;
    require_unit(data.background_color_g, "Camera2D background green")?;
    require_unit(data.background_color_b, "Camera2D background blue")?;
    require_unit(data.background_color_a, "Camera2D background alpha")?;
    if !data.viewport_x.is_finite()
        || !data.viewport_y.is_finite()
        || !data.viewport_width.is_finite()
        || !data.viewport_height.is_finite()
    {
        return Err(invalid_camera_2d("Camera2D viewport must be finite"));
    }
    if !(0.0..=1.0).contains(&data.viewport_x) || !(0.0..=1.0).contains(&data.viewport_y) {
        return Err(invalid_camera_2d("Camera2D viewport origin must be in [0, 1]"));
    }
    if data.viewport_width <= 0.0 || data.viewport_height <= 0.0 {
        return Err(invalid_camera_2d(
            "Camera2D viewport width and height must be greater than zero",
        ));
    }
    if data.viewport_x + data.viewport_width > 1.0 || data.viewport_y + data.viewport_height > 1.0 {
        return Err(invalid_camera_2d(
            "Camera2D viewport must fit within the normalized render target",
        ));
    }
    if data.clear_mode > 3 {
        return Err(invalid_camera_2d("Camera2D clear_mode must be 0, 1, 2, or 3"));
    }
    Ok(())
}

pub(super) fn pending_from_ffi(f: FfiCamera2D) -> PendingCamera2D {
    PendingCamera2D {
        zoom: f.zoom,
        background_color_r: f.background_color_r,
        background_color_g: f.background_color_g,
        background_color_b: f.background_color_b,
        background_color_a: f.background_color_a,
        viewport_x: f.viewport_x,
        viewport_y: f.viewport_y,
        viewport_width: f.viewport_width,
        viewport_height: f.viewport_height,
        target_texture: f.target_texture,
        zone_anchor: (f.zone_anchor.0 != 0).then(|| Entity::from(f.zone_anchor)),
        culling_mask: f.culling_mask,
        zone_layers: f.zone_layers,
        priority: f.priority,
        clear_mode: f.clear_mode,
        renderer_id: f.renderer_id,
    }
}

pub(super) fn ffi_from_pending(p: PendingCamera2D) -> FfiCamera2D {
    FfiCamera2D {
        zoom: p.zoom,
        background_color_r: p.background_color_r,
        background_color_g: p.background_color_g,
        background_color_b: p.background_color_b,
        background_color_a: p.background_color_a,
        viewport_x: p.viewport_x,
        viewport_y: p.viewport_y,
        viewport_width: p.viewport_width,
        viewport_height: p.viewport_height,
        target_texture: p.target_texture,
        zone_anchor: p.zone_anchor.map_or(FfiEntity(0), FfiEntity::from),
        culling_mask: p.culling_mask,
        zone_layers: p.zone_layers,
        priority: p.priority,
        clear_mode: p.clear_mode,
        renderer_id: p.renderer_id,
    }
}

pub(super) fn camera_to_ffi(camera: &Camera2D) -> FfiCamera2D {
    FfiCamera2D {
        zoom: camera.zoom,
        background_color_r: camera.background_color[0],
        background_color_g: camera.background_color[1],
        background_color_b: camera.background_color[2],
        background_color_a: camera.background_color[3],
        viewport_x: camera.viewport[0],
        viewport_y: camera.viewport[1],
        viewport_width: camera.viewport[2],
        viewport_height: camera.viewport[3],
        target_texture: camera.target_texture,
        zone_anchor: camera.zone_anchor.map_or(FfiEntity(0), FfiEntity::from),
        culling_mask: camera.culling_mask,
        zone_layers: camera.zone_layers,
        priority: camera.priority,
        clear_mode: camera.clear_mode,
        renderer_id: *camera.renderer.0.value().as_bytes(),
    }
}

pub(super) fn camera_from_ffi(camera: FfiCamera2D) -> Camera2D {
    Camera2D {
        zoom: camera.zoom,
        background_color: [
            camera.background_color_r,
            camera.background_color_g,
            camera.background_color_b,
            camera.background_color_a,
        ],
        viewport: [
            camera.viewport_x,
            camera.viewport_y,
            camera.viewport_width,
            camera.viewport_height,
        ],
        target_texture: camera.target_texture,
        zone_anchor: (camera.zone_anchor.0 != 0).then(|| Entity::from(camera.zone_anchor)),
        culling_mask: camera.culling_mask,
        zone_layers: camera.zone_layers,
        priority: camera.priority,
        clear_mode: camera.clear_mode,
        renderer: AcaciaRenderer2DId(AssetId::from_uuid(uuid::Uuid::from_bytes(camera.renderer_id))),
    }
}

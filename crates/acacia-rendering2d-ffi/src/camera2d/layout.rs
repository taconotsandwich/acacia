use crate::overlays::PendingCamera2D;
use crate::types::FfiCamera2D;
use acacia_core::engine::unsigned_size;
use acacia_core::{AssetId, Entity};
use acacia_render::AcaciaRenderer2DId;
use acacia_render2d::Camera2D;
use acacia_render2d::engine::{
    ValidatedCamera2D, camera_2d_clear_mode_raw, camera_2d_framing_mode_raw, camera_2d_pixel_snap_mode_raw,
    camera_2d_scaling_mode_raw, camera_2d_upscale_filter_raw, camera_2d_viewport_raw, check_camera_2d,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::types::FfiEntity;

pub(super) fn check_camera_2d_ffi(camera: FfiCamera2D) -> Result<ValidatedCamera2D, StatusCode> {
    let target_texture =
        acacia_scripting_core::conversions::texture_ref_value("target_texture", camera.target_texture)?;
    check_camera_2d(
        camera.zoom,
        [
            camera.background_color_r,
            camera.background_color_g,
            camera.background_color_b,
            camera.background_color_a,
        ],
        [
            camera.viewport_x,
            camera.viewport_y,
            camera.viewport_width,
            camera.viewport_height,
        ],
        target_texture,
        (camera.zone_anchor.0 != 0).then(|| Entity::from(camera.zone_anchor)),
        camera.culling_mask,
        camera.zone_layers,
        camera.priority,
        camera.clear_mode,
        AcaciaRenderer2DId(AssetId::from_uuid(uuid::Uuid::from_bytes(camera.renderer_id))),
        camera.scaling_mode,
        [camera.reference_width, camera.reference_height],
        camera.framing_mode,
        camera.pixel_snap_mode,
        camera.upscale_filter,
        camera.smooth_camera,
    )
    .map_err(|error| {
        set_last_error(&error.to_string());
        StatusCode::InvalidArgument
    })
}

impl Default for PendingCamera2D {
    fn default() -> Self {
        pending_from_ffi(camera_to_ffi(&Camera2D::default()))
    }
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
        scaling_mode: f.scaling_mode,
        framing_mode: f.framing_mode,
        pixel_snap_mode: f.pixel_snap_mode,
        reference_width: f.reference_width,
        reference_height: f.reference_height,
        upscale_filter: f.upscale_filter,
        smooth_camera: f.smooth_camera,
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
        scaling_mode: p.scaling_mode,
        framing_mode: p.framing_mode,
        pixel_snap_mode: p.pixel_snap_mode,
        reference_width: p.reference_width,
        reference_height: p.reference_height,
        upscale_filter: p.upscale_filter,
        smooth_camera: p.smooth_camera,
    }
}

pub(super) fn camera_to_ffi(camera: &Camera2D) -> FfiCamera2D {
    let background = camera.background_color();
    let viewport = camera_2d_viewport_raw(camera);
    let [reference_width, reference_height] = unsigned_size(camera.reference_resolution());
    FfiCamera2D {
        zoom: camera.zoom(),
        background_color_r: background[0],
        background_color_g: background[1],
        background_color_b: background[2],
        background_color_a: background[3],
        viewport_x: viewport[0],
        viewport_y: viewport[1],
        viewport_width: viewport[2],
        viewport_height: viewport[3],
        target_texture: acacia_scripting_core::types::FfiTextureRef::from(camera.target_texture()),
        zone_anchor: camera.zone_anchor().map_or(FfiEntity(0), FfiEntity::from),
        culling_mask: camera.culling_mask().value(),
        zone_layers: camera.zone_layers(),
        priority: camera.priority(),
        clear_mode: camera_2d_clear_mode_raw(camera),
        renderer_id: *camera.renderer().unwrap_or(AssetId::NIL).value().as_bytes(),
        scaling_mode: camera_2d_scaling_mode_raw(camera),
        framing_mode: camera_2d_framing_mode_raw(camera),
        pixel_snap_mode: camera_2d_pixel_snap_mode_raw(camera),
        reference_width,
        reference_height,
        upscale_filter: camera_2d_upscale_filter_raw(camera),
        smooth_camera: u8::from(camera.smooth_camera()),
    }
}

use acacia_core::ComponentTypeId;

use crate::error_buffer::set_last_error;
use crate::script_commands::PendingCamera2D;
use crate::status::StatusCode;
use crate::types::FfiCamera2D;

fn invalid_camera_2d(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

fn require_unit(value: f32, name: &str) -> Result<(), StatusCode> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(())
    } else {
        set_last_error(&format!("{name} must be finite and in [0, 1]"));
        Err(StatusCode::InvalidArgument)
    }
}

pub(super) fn validate_camera_2d(data: &FfiCamera2D) -> Result<(), StatusCode> {
    if !data.zoom.is_finite() || data.zoom <= 0.0 {
        return Err(invalid_camera_2d(
            "Camera2D zoom must be finite and greater than zero",
        ));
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
        return Err(invalid_camera_2d(
            "Camera2D viewport origin must be in [0, 1]",
        ));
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
        return Err(invalid_camera_2d(
            "Camera2D clear_mode must be 0, 1, 2, or 3",
        ));
    }
    Ok(())
}

/// Lower an `FfiCamera2D` into the core read-through overlay representation.
///
/// `acacia_render2d::Camera2D` cannot be named in the command/overlay layer of
/// `acacia-scripting-core`, so the overlay carries the fields as primitives. Mirrors the 3D camera's `pending_camera_from_ffi`.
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
        culling_mask: f.culling_mask,
        zone_layers: f.zone_layers,
        priority: f.priority,
        clear_mode: f.clear_mode,
        renderer_id: f.renderer_id,
    }
}

/// Reconstruct an `FfiCamera2D` from the core read-through overlay representation.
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
        culling_mask: p.culling_mask,
        zone_layers: p.zone_layers,
        priority: p.priority,
        clear_mode: p.clear_mode,
        renderer_id: p.renderer_id,
    }
}

/// Look up the `Camera2D` component type by name. Foundation requires that
/// `SpritePlugin` has registered it before any FFI call.
pub(super) fn camera2d_type_id(world: &acacia_ecs::World) -> Option<ComponentTypeId> {
    world
        .component_registry()
        .iter()
        .find(|info| info.name == "Camera2D")
        .map(|info| info.type_id)
}

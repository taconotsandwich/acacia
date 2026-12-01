use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// FFI-safe UICanvas data. The `document_id` is a 16-byte UUID (RFC 4122
/// big-endian). `render_mode` encodes: 0 = ScreenSpaceOverlay, 1 =
/// ScreenSpaceCamera, 2 = WorldSpace. `scale_mode` encodes: 0 =
/// ConstantPixelSize, 1 = ScaleWithScreenSize, 2 = ConstantPhysicalSize.
/// `screen_match_mode` encodes: 0 = MatchWidthOrHeight, 1 = Expand, 2 =
/// Shrink. `target_window` is an
/// acacia window id. `target_camera` is an entity handle for
/// ScreenSpaceCamera mode and is required when `render_mode` is
/// ScreenSpaceCamera. `world_placement` is an entity handle for WorldSpace mode
/// and is required when `render_mode` is WorldSpace.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiUiCanvas {
    pub document_id: [u8; 16],
    pub render_mode: u8,
    pub scale_mode: u8,
    pub target_window: u64,
    pub sort_layer: u8,
    pub sort_order: i16,
    pub target_camera: u64,
    pub world_placement: u64,
    pub reference_resolution_x: f32,
    pub reference_resolution_y: f32,
    pub screen_match_mode: u8,
    pub match_width_or_height: f32,
    pub pixels_per_unit: f32,
    pub world_size_x: f32,
    pub world_size_y: f32,
    pub depth_test: u8,
    pub face_camera: u8,
}

/// FFI-safe UICanvasMount data: the canvas `host` (an entity handle, 0 for a
/// canvas drawn on its own window) and the element of it, by slot and
/// generation, whose content box the mounted canvas fills.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiUiCanvasMount {
    pub host: u64,
    pub element_slot: u64,
    pub element_generation: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiUiElementTarget {
    pub slot: u64,
    pub generation: u32,
}

pub(crate) fn render_mode_to_u8(mode: acacia_ui_mount::RenderMode) -> u8 {
    match mode {
        acacia_ui_mount::RenderMode::ScreenSpaceOverlay => 0,
        acacia_ui_mount::RenderMode::ScreenSpaceCamera => 1,
        acacia_ui_mount::RenderMode::WorldSpace => 2,
    }
}

pub(crate) fn u8_to_render_mode(v: u8) -> Option<acacia_ui_mount::RenderMode> {
    match v {
        0 => Some(acacia_ui_mount::RenderMode::ScreenSpaceOverlay),
        1 => Some(acacia_ui_mount::RenderMode::ScreenSpaceCamera),
        2 => Some(acacia_ui_mount::RenderMode::WorldSpace),
        _ => None,
    }
}

pub(crate) fn scale_mode_to_u8(mode: acacia_ui_mount::CanvasScaleMode) -> u8 {
    match mode {
        acacia_ui_mount::CanvasScaleMode::ConstantPixelSize => 0,
        acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize => 1,
        acacia_ui_mount::CanvasScaleMode::ConstantPhysicalSize => 2,
    }
}

pub(crate) fn u8_to_scale_mode(v: u8) -> Option<acacia_ui_mount::CanvasScaleMode> {
    match v {
        0 => Some(acacia_ui_mount::CanvasScaleMode::ConstantPixelSize),
        1 => Some(acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize),
        2 => Some(acacia_ui_mount::CanvasScaleMode::ConstantPhysicalSize),
        _ => None,
    }
}

pub(crate) fn screen_match_mode_to_u8(mode: acacia_ui_mount::CanvasScreenMatchMode) -> u8 {
    match mode {
        acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight => 0,
        acacia_ui_mount::CanvasScreenMatchMode::Expand => 1,
        acacia_ui_mount::CanvasScreenMatchMode::Shrink => 2,
    }
}

pub(crate) fn u8_to_screen_match_mode(v: u8) -> Option<acacia_ui_mount::CanvasScreenMatchMode> {
    match v {
        0 => Some(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight),
        1 => Some(acacia_ui_mount::CanvasScreenMatchMode::Expand),
        2 => Some(acacia_ui_mount::CanvasScreenMatchMode::Shrink),
        _ => None,
    }
}

pub(crate) fn optional_entity_to_bits(entity: Option<acacia_core::Entity>) -> u64 {
    entity.map(FfiEntity::from).map(|entity| entity.0).unwrap_or(0)
}

pub(crate) fn bits_to_optional_entity(bits: u64) -> Option<acacia_core::Entity> {
    if bits == 0 {
        None
    } else {
        Some(acacia_core::Entity::from(FfiEntity(bits)))
    }
}

pub(crate) fn ui_document_handle(
    world: &acacia_ecs::World,
    document_id: [u8; 16],
) -> acacia_loader::Handle<acacia_ui_core::CompiledUiDocument> {
    let asset_id = acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(document_id));
    if asset_id == acacia_core::AssetId::NIL {
        return acacia_loader::Handle::new(asset_id);
    }

    world
        .get_resource::<acacia_loader::AssetServer>()
        .map(|server| server.load::<acacia_ui_core::CompiledUiDocument>(asset_id))
        .unwrap_or_else(|| acacia_loader::Handle::new(asset_id))
}

pub(crate) fn validate_target_camera(
    world: &acacia_ecs::World,
    target_camera_bits: u64,
) -> Result<Option<acacia_core::Entity>, StatusCode> {
    let Some(target_camera) = bits_to_optional_entity(target_camera_bits) else {
        return Ok(None);
    };

    if !world.is_alive(target_camera) {
        set_last_error("target camera entity is not alive");
        return Err(StatusCode::InvalidArgument);
    }
    if !acacia_render::is_camera_target(world, target_camera) {
        set_last_error("target camera entity is not registered as a render camera target");
        return Err(StatusCode::InvalidArgument);
    }

    Ok(Some(target_camera))
}

pub(crate) fn validate_world_placement(
    world: &acacia_ecs::World,
    world_placement_bits: u64,
) -> Result<Option<acacia_core::Entity>, StatusCode> {
    let Some(world_placement) = bits_to_optional_entity(world_placement_bits) else {
        return Ok(None);
    };

    if !world.is_alive(world_placement) {
        set_last_error("world placement entity is not alive");
        return Err(StatusCode::InvalidArgument);
    }
    #[cfg(feature = "dimension-2d")]
    if world
        .get_component::<acacia_ecs::transform2d::LocalTransform2D>(world_placement)
        .is_some()
    {
        return Ok(Some(world_placement));
    }
    #[cfg(feature = "dimension-3d")]
    if world
        .get_component::<acacia_ecs::LocalTransform3D>(world_placement)
        .is_some()
    {
        return Ok(Some(world_placement));
    }

    set_last_error("world placement entity has no transform in an enabled dimension");
    Err(StatusCode::InvalidArgument)
}

pub(crate) fn validate_screen_space_camera_target(
    mode: acacia_ui_mount::RenderMode,
    target_camera: Option<acacia_core::Entity>,
) -> Result<(), StatusCode> {
    if mode == acacia_ui_mount::RenderMode::ScreenSpaceCamera && target_camera.is_none() {
        set_last_error("screen-space camera UICanvas requires target_camera");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn validate_world_space_placement(
    mode: acacia_ui_mount::RenderMode,
    world_placement: Option<acacia_core::Entity>,
) -> Result<(), StatusCode> {
    if mode == acacia_ui_mount::RenderMode::WorldSpace && world_placement.is_none() {
        set_last_error("world-space UICanvas requires world_placement");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn validate_target_window(
    world: &acacia_ecs::World,
    target_window: u64,
) -> Result<acacia_window::WindowId, StatusCode> {
    let id = acacia_window::WindowId(target_window);
    if let Some(windows) = world.get_resource::<acacia_window::Windows>() {
        if !windows.contains(id) {
            set_last_error("target window does not exist");
            return Err(StatusCode::InvalidArgument);
        }
        return Ok(id);
    }
    if id != acacia_window::PRIMARY_WINDOW_ID {
        set_last_error("target window does not exist");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(id)
}

/// Whether `entity` is a live canvas, reporting why when it is not.
pub(crate) fn require_canvas(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if world.get_component::<acacia_ui_mount::UICanvas>(entity).is_none() {
        set_last_error("entity has no UICanvas");
        return Err(StatusCode::ComponentNotFound);
    }
    Ok(())
}

pub(crate) fn validate_canvas_world_settings(ffi: &FfiUiCanvas) -> Result<(), StatusCode> {
    if !ffi.reference_resolution_x.is_finite()
        || !ffi.reference_resolution_y.is_finite()
        || ffi.reference_resolution_x <= 0.0
        || ffi.reference_resolution_y <= 0.0
    {
        set_last_error("reference_resolution must be finite and greater than zero");
        return Err(StatusCode::InvalidArgument);
    }
    if !ffi.match_width_or_height.is_finite() || !(0.0..=1.0).contains(&ffi.match_width_or_height) {
        set_last_error("match_width_or_height must be finite and between 0 and 1");
        return Err(StatusCode::InvalidArgument);
    }
    if !ffi.pixels_per_unit.is_finite() || ffi.pixels_per_unit <= 0.0 {
        set_last_error("pixels_per_unit must be finite and greater than zero");
        return Err(StatusCode::InvalidArgument);
    }
    if !ffi.world_size_x.is_finite()
        || !ffi.world_size_y.is_finite()
        || ffi.world_size_x <= 0.0
        || ffi.world_size_y <= 0.0
    {
        set_last_error("world_size must be finite and greater than zero");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// FFI-safe UICanvas data. The `document_id` is a 16-byte UUID (RFC 4122
/// big-endian). `render_mode` encodes: 0 = ScreenSpaceOverlay, 1 =
/// ScreenSpaceCamera, 2 = WorldSpace. `scale_mode` encodes: 0 =
/// ConstantPixelSize, 1 = ScaleWithScreenSize. `screen_match_mode` encodes:
/// 0 = MatchWidthOrHeight, 1 = Expand, 2 = Shrink. `target_window` is an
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
    pub sort_order: i32,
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

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiUiEvent {
    pub event_type: u8,
    pub canvas_entity: u64,
    pub element_handle: u64,
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub button: u8,
}

pub(crate) fn render_mode_to_u8(mode: acacia_ui::RenderMode) -> u8 {
    match mode {
        acacia_ui::RenderMode::ScreenSpaceOverlay => 0,
        acacia_ui::RenderMode::ScreenSpaceCamera => 1,
        acacia_ui::RenderMode::WorldSpace => 2,
    }
}

pub(crate) fn u8_to_render_mode(v: u8) -> Option<acacia_ui::RenderMode> {
    match v {
        0 => Some(acacia_ui::RenderMode::ScreenSpaceOverlay),
        1 => Some(acacia_ui::RenderMode::ScreenSpaceCamera),
        2 => Some(acacia_ui::RenderMode::WorldSpace),
        _ => None,
    }
}

pub(crate) fn scale_mode_to_u8(mode: acacia_ui::CanvasScaleMode) -> u8 {
    match mode {
        acacia_ui::CanvasScaleMode::ConstantPixelSize => 0,
        acacia_ui::CanvasScaleMode::ScaleWithScreenSize => 1,
    }
}

pub(crate) fn u8_to_scale_mode(v: u8) -> Option<acacia_ui::CanvasScaleMode> {
    match v {
        0 => Some(acacia_ui::CanvasScaleMode::ConstantPixelSize),
        1 => Some(acacia_ui::CanvasScaleMode::ScaleWithScreenSize),
        _ => None,
    }
}

pub(crate) fn screen_match_mode_to_u8(mode: acacia_ui::CanvasScreenMatchMode) -> u8 {
    match mode {
        acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight => 0,
        acacia_ui::CanvasScreenMatchMode::Expand => 1,
        acacia_ui::CanvasScreenMatchMode::Shrink => 2,
    }
}

pub(crate) fn u8_to_screen_match_mode(v: u8) -> Option<acacia_ui::CanvasScreenMatchMode> {
    match v {
        0 => Some(acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight),
        1 => Some(acacia_ui::CanvasScreenMatchMode::Expand),
        2 => Some(acacia_ui::CanvasScreenMatchMode::Shrink),
        _ => None,
    }
}

pub(crate) fn optional_entity_to_bits(entity: Option<acacia_core::Entity>) -> u64 {
    entity
        .map(FfiEntity::from)
        .map(|entity| entity.0)
        .unwrap_or(0)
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
) -> acacia_loader::Handle<acacia_ui::UIDocument> {
    let asset_id = acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(document_id));
    if asset_id == acacia_core::AssetId::NIL {
        return acacia_loader::Handle::new(asset_id);
    }

    world
        .get_resource::<acacia_loader::AssetServer>()
        .map(|server| server.load::<acacia_ui::UIDocument>(asset_id))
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
    let is_camera_target = acacia_render::is_camera_target(world, target_camera)
        || world
            .get_resource::<acacia_render::CameraViewportProviders>()
            .is_some_and(|providers| providers.is_target_camera(world, target_camera));

    if !is_camera_target {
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
    if world
        .get_component::<acacia_ecs::transform2d::LocalTransform2D>(world_placement)
        .is_none()
        && world
            .get_component::<acacia_ecs::LocalTransform3D>(world_placement)
            .is_none()
    {
        set_last_error("world placement entity has no 2D or 3D transform component");
        return Err(StatusCode::InvalidArgument);
    }

    Ok(Some(world_placement))
}

pub(crate) fn validate_screen_space_camera_target(
    mode: acacia_ui::RenderMode,
    target_camera: Option<acacia_core::Entity>,
) -> Result<(), StatusCode> {
    if mode == acacia_ui::RenderMode::ScreenSpaceCamera && target_camera.is_none() {
        set_last_error("screen-space camera UICanvas requires target_camera");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn validate_world_space_placement(
    mode: acacia_ui::RenderMode,
    world_placement: Option<acacia_core::Entity>,
) -> Result<(), StatusCode> {
    if mode == acacia_ui::RenderMode::WorldSpace && world_placement.is_none() {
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

pub(crate) fn encode_element_handle(entity_bits: u64, dom_index: u32) -> u64 {
    (entity_bits & 0xFFFF_FFFF) << 32 | (dom_index as u64)
}

pub(crate) fn decode_element_handle(handle: u64) -> (u32, u32) {
    let entity_index = (handle >> 32) as u32;
    let dom_index = (handle & 0xFFFF_FFFF) as u32;
    (entity_index, dom_index)
}

/// Find the canvas entity in `UiDocumentStore` whose entity index matches
/// `entity_index`. Returns the full `Entity` if found.
pub(crate) fn find_canvas_entity(
    store: &acacia_ui::UiDocumentStore,
    entity_index: u32,
) -> Option<acacia_core::Entity> {
    store
        .iter()
        .map(|(&entity, _)| entity)
        .find(|&entity| entity.index() == entity_index)
}

pub(crate) fn set_node_attribute(node: &mut acacia_ui::DomNode, name: &str, value: String) {
    if let Some(attr) = node.attributes.iter_mut().find(|(key, _)| key == name) {
        attr.1 = value;
    } else {
        node.attributes.push((name.to_owned(), value));
    }
}

pub(crate) fn remove_node_attribute(node: &mut acacia_ui::DomNode, name: &str) {
    node.attributes.retain(|(key, _)| key != name);
}

pub(crate) fn sync_class_attribute(node: &mut acacia_ui::DomNode) {
    let class_value = node.classes.join(" ");
    if class_value.is_empty() {
        remove_node_attribute(node, "class");
    } else {
        set_node_attribute(node, "class", class_value);
    }
}

pub(crate) fn push_ui_event(
    event_queue: *mut acacia_ui::UiEventQueue,
    event_type: acacia_ui::UiEventType,
    canvas: acacia_core::Entity,
    dom_index: u32,
    position: [f32; 2],
    delta: [f32; 2],
    button: u8,
) {
    if event_queue.is_null() {
        return;
    }

    unsafe {
        (*event_queue).push(acacia_ui::UiEvent {
            event_type,
            canvas,
            dom_index,
            position,
            delta,
            button,
        });
    }
}

/// Read a UTF-8 string from a raw pointer + length.
///
/// Returns `None` and sets the last error on failure.
pub(crate) unsafe fn read_str(ptr: *const u8, len: i32) -> Option<String> {
    if len < 0 {
        set_last_error("negative string length");
        return None;
    }
    if len == 0 {
        return Some(String::new());
    }
    if ptr.is_null() {
        set_last_error("null string pointer");
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    match std::str::from_utf8(bytes) {
        Ok(s) => Some(s.to_owned()),
        Err(_) => {
            set_last_error("string is not valid UTF-8");
            None
        }
    }
}

/// Write a string to FFI output pointers. The string is leaked as a boxed
/// byte slice; the caller must free it with `acacia_ui_free_string`.
pub(crate) unsafe fn write_string_out(s: &str, out_ptr: *mut *const u8, out_len: *mut i32) {
    let bytes = s.to_owned().into_bytes().into_boxed_slice();
    let ptr = bytes.as_ptr();
    let len = bytes.len() as i32;
    std::mem::forget(bytes);
    unsafe {
        *out_ptr = ptr;
        *out_len = len;
    }
}

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

use acacia_ui_layout::DirtyFlags;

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

fn render_mode_to_u8(mode: acacia_ui::RenderMode) -> u8 {
    match mode {
        acacia_ui::RenderMode::ScreenSpaceOverlay => 0,
        acacia_ui::RenderMode::ScreenSpaceCamera => 1,
        acacia_ui::RenderMode::WorldSpace => 2,
    }
}

fn u8_to_render_mode(v: u8) -> Option<acacia_ui::RenderMode> {
    match v {
        0 => Some(acacia_ui::RenderMode::ScreenSpaceOverlay),
        1 => Some(acacia_ui::RenderMode::ScreenSpaceCamera),
        2 => Some(acacia_ui::RenderMode::WorldSpace),
        _ => None,
    }
}

fn scale_mode_to_u8(mode: acacia_ui::CanvasScaleMode) -> u8 {
    match mode {
        acacia_ui::CanvasScaleMode::ConstantPixelSize => 0,
        acacia_ui::CanvasScaleMode::ScaleWithScreenSize => 1,
    }
}

fn u8_to_scale_mode(v: u8) -> Option<acacia_ui::CanvasScaleMode> {
    match v {
        0 => Some(acacia_ui::CanvasScaleMode::ConstantPixelSize),
        1 => Some(acacia_ui::CanvasScaleMode::ScaleWithScreenSize),
        _ => None,
    }
}

fn screen_match_mode_to_u8(mode: acacia_ui::CanvasScreenMatchMode) -> u8 {
    match mode {
        acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight => 0,
        acacia_ui::CanvasScreenMatchMode::Expand => 1,
        acacia_ui::CanvasScreenMatchMode::Shrink => 2,
    }
}

fn u8_to_screen_match_mode(v: u8) -> Option<acacia_ui::CanvasScreenMatchMode> {
    match v {
        0 => Some(acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight),
        1 => Some(acacia_ui::CanvasScreenMatchMode::Expand),
        2 => Some(acacia_ui::CanvasScreenMatchMode::Shrink),
        _ => None,
    }
}

fn optional_entity_to_bits(entity: Option<acacia_core::Entity>) -> u64 {
    entity
        .map(FfiEntity::from)
        .map(|entity| entity.0)
        .unwrap_or(0)
}

fn bits_to_optional_entity(bits: u64) -> Option<acacia_core::Entity> {
    if bits == 0 {
        None
    } else {
        Some(acacia_core::Entity::from(FfiEntity(bits)))
    }
}

fn ui_document_handle(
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

fn validate_target_camera(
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

fn validate_world_placement(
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

fn validate_screen_space_camera_target(
    mode: acacia_ui::RenderMode,
    target_camera: Option<acacia_core::Entity>,
) -> Result<(), StatusCode> {
    if mode == acacia_ui::RenderMode::ScreenSpaceCamera && target_camera.is_none() {
        set_last_error("screen-space camera UICanvas requires target_camera");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

fn validate_world_space_placement(
    mode: acacia_ui::RenderMode,
    world_placement: Option<acacia_core::Entity>,
) -> Result<(), StatusCode> {
    if mode == acacia_ui::RenderMode::WorldSpace && world_placement.is_none() {
        set_last_error("world-space UICanvas requires world_placement");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

fn validate_target_window(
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

fn validate_canvas_world_settings(ffi: &FfiUiCanvas) -> Result<(), StatusCode> {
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

fn encode_element_handle(entity_bits: u64, dom_index: u32) -> u64 {
    (entity_bits & 0xFFFF_FFFF) << 32 | (dom_index as u64)
}

fn decode_element_handle(handle: u64) -> (u32, u32) {
    let entity_index = (handle >> 32) as u32;
    let dom_index = (handle & 0xFFFF_FFFF) as u32;
    (entity_index, dom_index)
}

/// Find the canvas entity in `UiDocumentStore` whose entity index matches
/// `entity_index`. Returns the full `Entity` if found.
fn find_canvas_entity(
    store: &acacia_ui::UiDocumentStore,
    entity_index: u32,
) -> Option<acacia_core::Entity> {
    store
        .iter()
        .map(|(&entity, _)| entity)
        .find(|&entity| entity.index() == entity_index)
}

fn set_node_attribute(node: &mut acacia_ui::DomNode, name: &str, value: String) {
    if let Some(attr) = node.attributes.iter_mut().find(|(key, _)| key == name) {
        attr.1 = value;
    } else {
        node.attributes.push((name.to_owned(), value));
    }
}

fn remove_node_attribute(node: &mut acacia_ui::DomNode, name: &str) {
    node.attributes.retain(|(key, _)| key != name);
}

fn sync_class_attribute(node: &mut acacia_ui::DomNode) {
    let class_value = node.classes.join(" ");
    if class_value.is_empty() {
        remove_node_attribute(node, "class");
    } else {
        set_node_attribute(node, "class", class_value);
    }
}

fn push_ui_event(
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
unsafe fn read_str(ptr: *const u8, len: i32) -> Option<String> {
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
unsafe fn write_string_out(s: &str, out_ptr: *mut *const u8, out_len: *mut i32) {
    let bytes = s.to_owned().into_bytes().into_boxed_slice();
    let ptr = bytes.as_ptr();
    let len = bytes.len() as i32;
    std::mem::forget(bytes);
    unsafe {
        *out_ptr = ptr;
        *out_len = len;
    }
}

// ---------------------------------------------------------------------------
// UICanvas CRUD
// ---------------------------------------------------------------------------

/// # Safety
///
/// `out_data` must point to a valid, writable `FfiUiCanvas`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_canvas_get(
    entity: FfiEntity,
    out_data: *mut FfiUiCanvas,
) -> StatusCode {
    if out_data.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<acacia_ui::UICanvas>(e) {
            Some(canvas) => {
                let doc_id = *canvas.document.id().uuid().as_bytes();
                unsafe {
                    *out_data = FfiUiCanvas {
                        document_id: doc_id,
                        render_mode: render_mode_to_u8(canvas.mode),
                        scale_mode: scale_mode_to_u8(canvas.scale_mode),
                        target_window: canvas.target_window.0,
                        sort_order: canvas.sort_order,
                        target_camera: optional_entity_to_bits(canvas.target_camera),
                        world_placement: optional_entity_to_bits(canvas.world_placement),
                        reference_resolution_x: canvas.reference_resolution[0],
                        reference_resolution_y: canvas.reference_resolution[1],
                        screen_match_mode: screen_match_mode_to_u8(canvas.screen_match_mode),
                        match_width_or_height: canvas.match_width_or_height,
                        pixels_per_unit: canvas.pixels_per_unit,
                        world_size_x: canvas.world_size[0],
                        world_size_y: canvas.world_size[1],
                        depth_test: u8::from(canvas.depth_test),
                        face_camera: u8::from(canvas.face_camera),
                    };
                }
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no UICanvas");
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
/// `data` must point to a valid, readable `FfiUiCanvas`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_canvas_set(
    entity: FfiEntity,
    data: *const FfiUiCanvas,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let ffi = unsafe { *data };
        let mode = match u8_to_render_mode(ffi.render_mode) {
            Some(m) => m,
            None => {
                set_last_error("invalid render mode");
                return StatusCode::InvalidArgument;
            }
        };
        let scale_mode = match u8_to_scale_mode(ffi.scale_mode) {
            Some(m) => m,
            None => {
                set_last_error("invalid scale mode");
                return StatusCode::InvalidArgument;
            }
        };
        let screen_match_mode = match u8_to_screen_match_mode(ffi.screen_match_mode) {
            Some(mode) => mode,
            None => {
                set_last_error("invalid screen match mode");
                return StatusCode::InvalidArgument;
            }
        };
        let target_camera = match validate_target_camera(world, ffi.target_camera) {
            Ok(target_camera) => target_camera,
            Err(status) => return status,
        };
        let world_placement = match validate_world_placement(world, ffi.world_placement) {
            Ok(world_placement) => world_placement,
            Err(status) => return status,
        };
        if let Err(status) = validate_screen_space_camera_target(mode, target_camera) {
            return status;
        }
        if let Err(status) = validate_world_space_placement(mode, world_placement) {
            return status;
        }
        let target_window = match validate_target_window(world, ffi.target_window) {
            Ok(target_window) => target_window,
            Err(status) => return status,
        };
        if let Err(status) = validate_canvas_world_settings(&ffi) {
            return status;
        }
        let document = ui_document_handle(world, ffi.document_id);
        match world.get_component_mut::<acacia_ui::UICanvas>(e) {
            Some(canvas) => {
                canvas.document = document;
                canvas.mode = mode;
                canvas.scale_mode = scale_mode;
                canvas.target_window = target_window;
                canvas.sort_order = ffi.sort_order;
                canvas.target_camera = target_camera;
                canvas.world_placement = world_placement;
                canvas.reference_resolution =
                    [ffi.reference_resolution_x, ffi.reference_resolution_y];
                canvas.screen_match_mode = screen_match_mode;
                canvas.match_width_or_height = ffi.match_width_or_height;
                canvas.pixels_per_unit = ffi.pixels_per_unit;
                canvas.world_size = [ffi.world_size_x, ffi.world_size_y];
                canvas.depth_test = ffi.depth_test != 0;
                canvas.face_camera = ffi.face_camera != 0;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no UICanvas");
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
/// `data` must point to a valid, readable `FfiUiCanvas`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_canvas_add(
    entity: FfiEntity,
    data: *const FfiUiCanvas,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world.get_component::<acacia_ui::UICanvas>(e).is_some() {
            set_last_error("entity already has a UICanvas");
            return StatusCode::AlreadyExists;
        }
        let ffi = unsafe { *data };
        let mode = match u8_to_render_mode(ffi.render_mode) {
            Some(m) => m,
            None => {
                set_last_error("invalid render mode");
                return StatusCode::InvalidArgument;
            }
        };
        let scale_mode = match u8_to_scale_mode(ffi.scale_mode) {
            Some(m) => m,
            None => {
                set_last_error("invalid scale mode");
                return StatusCode::InvalidArgument;
            }
        };
        let screen_match_mode = match u8_to_screen_match_mode(ffi.screen_match_mode) {
            Some(mode) => mode,
            None => {
                set_last_error("invalid screen match mode");
                return StatusCode::InvalidArgument;
            }
        };
        let target_camera = match validate_target_camera(world, ffi.target_camera) {
            Ok(target_camera) => target_camera,
            Err(status) => return status,
        };
        let world_placement = match validate_world_placement(world, ffi.world_placement) {
            Ok(world_placement) => world_placement,
            Err(status) => return status,
        };
        if let Err(status) = validate_screen_space_camera_target(mode, target_camera) {
            return status;
        }
        if let Err(status) = validate_world_space_placement(mode, world_placement) {
            return status;
        }
        let target_window = match validate_target_window(world, ffi.target_window) {
            Ok(target_window) => target_window,
            Err(status) => return status,
        };
        if let Err(status) = validate_canvas_world_settings(&ffi) {
            return status;
        }
        let document = ui_document_handle(world, ffi.document_id);
        let canvas = acacia_ui::UICanvas {
            document,
            mode,
            scale_mode,
            target_window,
            sort_order: ffi.sort_order,
            target_camera,
            world_placement,
            reference_resolution: [ffi.reference_resolution_x, ffi.reference_resolution_y],
            screen_match_mode,
            match_width_or_height: ffi.match_width_or_height,
            pixels_per_unit: ffi.pixels_per_unit,
            world_size: [ffi.world_size_x, ffi.world_size_y],
            depth_test: ffi.depth_test != 0,
            face_camera: ffi.face_camera != 0,
        };
        world.insert(e, canvas);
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
/// The entity must be a valid entity handle.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_canvas_remove(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world.remove_component::<acacia_ui::UICanvas>(e) {
            StatusCode::Ok
        } else {
            set_last_error("entity has no UICanvas");
            StatusCode::ComponentNotFound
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
/// `markup_ptr` must point to `markup_len` bytes of valid UTF-8 markup.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_canvas_set_markup(
    entity: FfiEntity,
    markup_ptr: *const u8,
    markup_len: i32,
) -> StatusCode {
    let markup = match unsafe { read_str(markup_ptr, markup_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let Some(canvas) = world.get_component::<acacia_ui::UICanvas>(e) else {
            set_last_error("entity does not have a UICanvas");
            return StatusCode::ComponentNotFound;
        };

        let mode = canvas.mode;
        let scale_mode = canvas.scale_mode;
        let target_window = canvas.target_window;
        let sort_order = canvas.sort_order;
        let target_camera = canvas.target_camera;
        let world_placement = canvas.world_placement;
        let reference_resolution = canvas.reference_resolution;
        let screen_match_mode = canvas.screen_match_mode;
        let match_width_or_height = canvas.match_width_or_height;
        let pixels_per_unit = canvas.pixels_per_unit;
        let world_size = canvas.world_size;
        let depth_test = canvas.depth_test;
        let face_camera = canvas.face_camera;

        let doc = acacia_ui::parse_ui_document(&markup);
        let new_state = acacia_ui::systems::build_canvas_state_from_doc(
            &doc,
            // Inline markup has no catalog key to anchor relative `<link>` hrefs.
            None,
            mode,
            scale_mode,
            target_window,
            sort_order,
            target_camera,
            world_placement,
            reference_resolution,
            screen_match_mode,
            match_width_or_height,
            pixels_per_unit,
            world_size,
            depth_test,
            face_camera,
        );

        let event_queue_ptr = world
            .get_resource_mut::<acacia_ui::UiEventQueue>()
            .map(|queue| queue as *mut acacia_ui::UiEventQueue)
            .unwrap_or(std::ptr::null_mut());
        let store = match world.get_resource_mut::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };

        if let Some(old_state) = store.remove(e) {
            push_ui_event(
                event_queue_ptr,
                acacia_ui::UiEventType::Unmounted,
                e,
                old_state.dom.root,
                [0.0, 0.0],
                [0.0, 0.0],
                0,
            );
        }

        let root = new_state.dom.root;
        store.insert(e, new_state);
        push_ui_event(
            event_queue_ptr,
            acacia_ui::UiEventType::Mounted,
            e,
            root,
            [0.0, 0.0],
            [0.0, 0.0],
            0,
        );
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

// ---------------------------------------------------------------------------
// DOM queries
// ---------------------------------------------------------------------------

/// # Safety
///
/// `selector_ptr` must point to `selector_len` bytes of valid UTF-8.
/// `out_handle` must point to a valid, writable `u64`. None may be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_query(
    entity: FfiEntity,
    selector_ptr: *const u8,
    selector_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let selector = match unsafe { read_str(selector_ptr, selector_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let store = match world.get_resource::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let state = match store.get(e) {
            Some(s) => s,
            None => {
                set_last_error("entity has no UI document state");
                return StatusCode::ComponentNotFound;
            }
        };
        match state.dom.query_selector(&selector) {
            Some(dom_index) => {
                unsafe { *out_handle = encode_element_handle(entity.0, dom_index) };
                StatusCode::Ok
            }
            None => {
                set_last_error("no element matched the selector");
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
/// `selector_ptr` must point to `selector_len` bytes of valid UTF-8.
/// `out_handle` must point to a valid, writable `u64`. None may be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_query_on(
    canvas_entity: FfiEntity,
    selector_ptr: *const u8,
    selector_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    unsafe { acacia_ui_query(canvas_entity, selector_ptr, selector_len, out_handle) }
}

/// # Safety
///
/// `out_handle` must point to a valid, writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_hit_test(
    canvas_entity: FfiEntity,
    x: f32,
    y: f32,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    if !x.is_finite() || !y.is_finite() {
        set_last_error("hit-test position must be finite");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(canvas_entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let store = match world.get_resource::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let state = match store.get(e) {
            Some(s) => s,
            None => {
                set_last_error("entity has no UI document state");
                return StatusCode::ComponentNotFound;
            }
        };
        let handle = acacia_ui::hit_test_canvas_at(state, [x, y])
            .map(|dom_index| encode_element_handle(canvas_entity.0, dom_index))
            .unwrap_or(0);
        unsafe { *out_handle = handle };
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
/// `out_handle` must point to a valid, writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_hit_test_window(
    canvas_entity: FfiEntity,
    x: f32,
    y: f32,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    if !x.is_finite() || !y.is_finite() {
        set_last_error("hit-test position must be finite");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(canvas_entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let store = match world.get_resource::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let state = match store.get(e) {
            Some(s) => s,
            None => {
                set_last_error("entity has no UI document state");
                return StatusCode::ComponentNotFound;
            }
        };
        let handle = acacia_ui::hit_test_canvas_from_window(world, state, [x, y])
            .map(|dom_index| encode_element_handle(canvas_entity.0, dom_index))
            .unwrap_or(0);
        unsafe { *out_handle = handle };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

// ---------------------------------------------------------------------------
// Element text
// ---------------------------------------------------------------------------

/// # Safety
///
/// `out_ptr` must point to a valid, writable `*const u8`.
/// `out_len` must point to a valid, writable `i32`. Neither may be null.
/// The returned string must be freed with `acacia_ui_free_string`.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_get_text(
    element_handle: u64,
    out_ptr: *mut *const u8,
    out_len: *mut i32,
) -> StatusCode {
    if out_ptr.is_null() || out_len.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world(|world| {
        let store = match world.get_resource::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        let text = state
            .dom
            .node(dom_index)
            .text_content
            .as_deref()
            .unwrap_or("");
        unsafe { write_string_out(text, out_ptr, out_len) };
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
/// `text_ptr` must point to `text_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_set_text(
    element_handle: u64,
    text_ptr: *const u8,
    text_len: i32,
) -> StatusCode {
    let text = match unsafe { read_str(text_ptr, text_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world_mut(|world| {
        let store = match world.get_resource_mut::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get_mut(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        let current_text = state
            .dom
            .node(dom_index)
            .text_content
            .as_deref()
            .unwrap_or("");
        if current_text == text {
            return StatusCode::Ok;
        }
        state.dom.node_mut(dom_index).text_content =
            if text.is_empty() { None } else { Some(text) };
        state.dom.mark_dirty(
            dom_index,
            DirtyFlags::PAINT_DIRTY | DirtyFlags::LAYOUT_DIRTY,
        );
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

// ---------------------------------------------------------------------------
// Element attributes
// ---------------------------------------------------------------------------

/// # Safety
///
/// `name_ptr` must point to `name_len` bytes of valid UTF-8.
/// `value_ptr` must point to `value_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_set_attribute(
    element_handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    value_ptr: *const u8,
    value_len: i32,
) -> StatusCode {
    let name = match unsafe { read_str(name_ptr, name_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };
    let value = match unsafe { read_str(value_ptr, value_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world_mut(|world| {
        let store = match world.get_resource_mut::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get_mut(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        let dirty = {
            let node = state.dom.node_mut(dom_index);
            let current_attr = node
                .attributes
                .iter()
                .find(|(key, _)| key == &name)
                .map(|(_, existing)| existing.clone());
            match name.as_str() {
                "id" => {
                    let next_id = if value.is_empty() {
                        None
                    } else {
                        Some(value.clone())
                    };
                    if current_attr.as_deref() == Some(value.as_str()) && node.id == next_id {
                        return StatusCode::Ok;
                    }
                    set_node_attribute(node, &name, value.clone());
                    node.id = next_id;
                    DirtyFlags::STYLE_DIRTY
                }
                "class" => {
                    let next_classes: Vec<String> =
                        value.split_whitespace().map(String::from).collect();
                    if current_attr.as_deref() == Some(value.as_str())
                        && node.classes == next_classes
                    {
                        return StatusCode::Ok;
                    }
                    set_node_attribute(node, &name, value.clone());
                    node.classes = next_classes;
                    DirtyFlags::STYLE_DIRTY
                }
                "style" => {
                    if current_attr.as_deref() == Some(value.as_str()) {
                        return StatusCode::Ok;
                    }
                    set_node_attribute(node, &name, value.clone());
                    DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY
                }
                _ if name.starts_with("style:") => {
                    if current_attr.as_deref() == Some(value.as_str()) {
                        return StatusCode::Ok;
                    }
                    set_node_attribute(node, &name, value.clone());
                    DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY
                }
                _ => {
                    if current_attr.as_deref() == Some(value.as_str()) {
                        return StatusCode::Ok;
                    }
                    set_node_attribute(node, &name, value.clone());
                    DirtyFlags::empty()
                }
            }
        };
        if !dirty.is_empty() {
            state.dom.mark_dirty(dom_index, dirty);
        }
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
/// `name_ptr` must point to `name_len` bytes of valid UTF-8.
/// `out_ptr` must point to a valid, writable `*const u8`.
/// `out_len` must point to a valid, writable `i32`.
/// The returned string must be freed with `acacia_ui_free_string`.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_get_attribute(
    element_handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    out_ptr: *mut *const u8,
    out_len: *mut i32,
) -> StatusCode {
    if out_ptr.is_null() || out_len.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let name = match unsafe { read_str(name_ptr, name_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world(|world| {
        let store = match world.get_resource::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        let node = state.dom.node(dom_index);
        let Some(value) = node
            .attributes
            .iter()
            .find(|(k, _)| k == &name)
            .map(|(_, v)| v.as_str())
        else {
            set_last_error("attribute not found");
            return StatusCode::ComponentNotFound;
        };
        unsafe { write_string_out(value, out_ptr, out_len) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

// ---------------------------------------------------------------------------
// Element style
// ---------------------------------------------------------------------------

/// # Safety
///
/// `property_ptr` must point to `property_len` bytes of valid UTF-8.
/// `value_ptr` must point to `value_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_set_style(
    element_handle: u64,
    property_ptr: *const u8,
    property_len: i32,
    value_ptr: *const u8,
    value_len: i32,
) -> StatusCode {
    let property = match unsafe { read_str(property_ptr, property_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };
    let value = match unsafe { read_str(value_ptr, value_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world_mut(|world| {
        let store = match world.get_resource_mut::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get_mut(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        let node = state.dom.node_mut(dom_index);
        let style_attr_name = format!("style:{property}");
        let current_attr = node
            .attributes
            .iter()
            .find(|(key, _)| key == &style_attr_name)
            .map(|(_, existing)| existing.clone());
        if (value.is_empty() && current_attr.is_none())
            || current_attr.as_deref() == Some(value.as_str())
        {
            return StatusCode::Ok;
        }
        if value.is_empty() {
            remove_node_attribute(node, &style_attr_name);
        } else {
            set_node_attribute(node, &style_attr_name, value);
        }
        state.dom.mark_dirty(
            dom_index,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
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
/// `property_ptr` must point to `property_len` bytes of valid UTF-8.
/// `out_ptr` must point to a valid, writable `*const u8`.
/// `out_len` must point to a valid, writable `i32`.
/// The returned string must be freed with `acacia_ui_free_string`.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_get_style(
    element_handle: u64,
    property_ptr: *const u8,
    property_len: i32,
    out_ptr: *mut *const u8,
    out_len: *mut i32,
) -> StatusCode {
    if out_ptr.is_null() || out_len.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let property = match unsafe { read_str(property_ptr, property_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world(|world| {
        let store = match world.get_resource::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        let node = state.dom.node(dom_index);
        let style_attr_name = format!("style:{property}");
        let value = node
            .attributes
            .iter()
            .find(|(k, _)| k == &style_attr_name)
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        unsafe { write_string_out(value, out_ptr, out_len) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

// ---------------------------------------------------------------------------
// Element classes
// ---------------------------------------------------------------------------

/// # Safety
///
/// `class_ptr` must point to `class_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_add_class(
    element_handle: u64,
    class_ptr: *const u8,
    class_len: i32,
) -> StatusCode {
    let class = match unsafe { read_str(class_ptr, class_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world_mut(|world| {
        let store = match world.get_resource_mut::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get_mut(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        let node = state.dom.node_mut(dom_index);
        if node.classes.iter().any(|c| c == &class) {
            return StatusCode::Ok;
        }
        node.classes.push(class);
        sync_class_attribute(node);
        state.dom.mark_dirty(dom_index, DirtyFlags::STYLE_DIRTY);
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
/// `class_ptr` must point to `class_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_remove_class(
    element_handle: u64,
    class_ptr: *const u8,
    class_len: i32,
) -> StatusCode {
    let class = match unsafe { read_str(class_ptr, class_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world_mut(|world| {
        let store = match world.get_resource_mut::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get_mut(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        let node = state.dom.node_mut(dom_index);
        if !node.classes.iter().any(|c| c == &class) {
            return StatusCode::Ok;
        }
        node.classes.retain(|c| c != &class);
        sync_class_attribute(node);
        state.dom.mark_dirty(dom_index, DirtyFlags::STYLE_DIRTY);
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
/// `class_ptr` must point to `class_len` bytes of valid UTF-8.
/// `out_result` must point to a valid, writable `u8`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_has_class(
    element_handle: u64,
    class_ptr: *const u8,
    class_len: i32,
    out_result: *mut u8,
) -> StatusCode {
    if out_result.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let class = match unsafe { read_str(class_ptr, class_len) } {
        Some(s) => s,
        None => return StatusCode::InvalidArgument,
    };

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world(|world| {
        let store = match world.get_resource::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        let node = state.dom.node(dom_index);
        let has = node.classes.iter().any(|c| c == &class);
        unsafe { *out_result = if has { 1 } else { 0 } };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

// ---------------------------------------------------------------------------
// Element state and UI events
// ---------------------------------------------------------------------------

/// # Safety
///
/// `out_state` must point to a valid, writable `u8`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_get_pseudo_state(
    element_handle: u64,
    out_state: *mut u8,
) -> StatusCode {
    if out_state.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world(|world| {
        let store = match world.get_resource::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        unsafe {
            *out_state = state.dom.node(dom_index).pseudo_state.bits();
        }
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
/// `out_events` must point to `out_capacity` writable events when capacity is
/// greater than zero. The function drains the events it copies.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_events_read(
    out_events: *mut FfiUiEvent,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 || (out_events.is_null() && out_capacity > 0) {
        set_last_error("invalid UI event output buffer");
        return -1;
    }
    if out_capacity == 0 {
        return 0;
    }

    with_world_mut(|world| {
        let Some(queue) = world.get_resource_mut::<acacia_ui::UiEventQueue>() else {
            return 0;
        };
        let count = (out_capacity as usize).min(queue.events.len());
        for (index, event) in queue.events.drain(0..count).enumerate() {
            let canvas_entity = FfiEntity::from(event.canvas).0;
            let ffi = FfiUiEvent {
                event_type: event.event_type as u8,
                canvas_entity,
                element_handle: encode_element_handle(canvas_entity, event.dom_index),
                x: event.position[0],
                y: event.position[1],
                dx: event.delta[0],
                dy: event.delta[1],
                button: event.button,
            };
            unsafe {
                out_events.add(index).write(ffi);
            }
        }
        count as i32
    })
    .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// String deallocation
// ---------------------------------------------------------------------------

/// # Safety
///
/// `ptr` and `len` must describe a boxed byte slice previously returned by
/// one of the `get_text`, `get_attribute`, or `get_style` functions.
/// Calling this with any other pointer/length is undefined behavior.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_free_string(ptr: *const u8, len: i32) -> StatusCode {
    if !ptr.is_null() && len > 0 {
        let _ = unsafe {
            Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                ptr as *mut u8,
                len as usize,
            ))
        };
    }
    StatusCode::Ok
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup() -> World {
        clear_world_ptr();
        let mut world = World::new();
        world.register_component::<acacia_ui::UICanvas>("UICanvas");
        world.insert_resource(acacia_ui::UiDocumentStore::new());
        world.insert_resource(acacia_ui::UiEventQueue::new());
        world
    }

    fn setup_with_canvas(world: &mut World) -> (FfiEntity, acacia_core::Entity) {
        let e = world.spawn();
        let ffi_e = FfiEntity::from(e);

        let canvas = acacia_ui::UICanvas {
            document: acacia_loader::Handle::new(acacia_core::AssetId::from_uuid(
                uuid::Uuid::from_bytes([0u8; 16]),
            )),
            mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
        };
        world.insert(e, canvas);

        let mut state = acacia_ui::UICanvasState {
            dom: acacia_ui::DomTree::new(),
            layout_tree: acacia_ui_layout::LayoutTree::new(),
            paint_list: acacia_ui_paint::PaintList::new(),
            shaped_text: std::collections::HashMap::new(),
            shaped_text_keys: std::collections::HashMap::new(),
            shaped_text_atlas_keys: std::collections::HashMap::new(),
            measure_cache: std::collections::HashMap::new(),
            stylesheets: Vec::new(),
            pending_css_keys: Vec::new(),
            css_handles: Vec::new(),
            needs_full_rebuild: false,
            last_layout_size: None,
            render_mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            transitions: std::collections::HashMap::new(),
            geometry_cache: acacia_ui::geometry_cache::GeometryCache::new(),
            hovered_node: None,
            pressed_node: None,
            compositor_opacity: std::collections::HashMap::new(),
        };
        let div_idx = state.dom.add_node(0, "div");
        state.dom.node_mut(div_idx).text_content = Some("Hello".to_owned());
        state
            .dom
            .node_mut(div_idx)
            .classes
            .push("active".to_owned());
        state.dom.node_mut(div_idx).id = Some("main".to_owned());

        let store = world
            .get_resource_mut::<acacia_ui::UiDocumentStore>()
            .unwrap();
        store.insert(e, state);

        (ffi_e, e)
    }

    fn query_div_handle(ffi_e: FfiEntity) -> u64 {
        let selector = b"div";
        let mut handle: u64 = 0;
        let status = unsafe {
            acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle)
        };
        assert_eq!(status, StatusCode::Ok);
        handle
    }

    fn clear_dom_dirty(world: &mut World, entity: acacia_core::Entity) {
        let store = world
            .get_resource_mut::<acacia_ui::UiDocumentStore>()
            .unwrap();
        let state = store.get_mut(entity).unwrap();
        for node in &mut state.dom.nodes {
            node.dirty = DirtyFlags::empty();
        }
    }

    fn node_dirty(world: &World, entity: acacia_core::Entity, dom_index: u32) -> DirtyFlags {
        let store = world.get_resource::<acacia_ui::UiDocumentStore>().unwrap();
        let state = store.get(entity).unwrap();
        state.dom.node(dom_index).dirty
    }

    fn default_ffi_canvas() -> FfiUiCanvas {
        FfiUiCanvas {
            document_id: [0; 16],
            render_mode: 0,
            scale_mode: 0,
            target_window: 0,
            sort_order: 0,
            target_camera: 0,
            world_placement: 0,
            reference_resolution_x: 960.0,
            reference_resolution_y: 540.0,
            screen_match_mode: 0,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size_x: 1.0,
            world_size_y: 1.0,
            depth_test: 1,
            face_camera: 0,
        }
    }

    #[test]
    fn free_string_valid_allocation() {
        let s = "hello world".to_owned();
        let bytes = s.into_bytes().into_boxed_slice();
        let ptr = bytes.as_ptr();
        let len = bytes.len() as i32;
        std::mem::forget(bytes);

        let status = unsafe { acacia_ui_free_string(ptr, len) };
        assert_eq!(status, StatusCode::Ok);
    }

    #[test]
    fn free_string_null_ptr() {
        let status = unsafe { acacia_ui_free_string(std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::Ok);
    }

    #[test]
    fn free_string_zero_len() {
        let status = unsafe { acacia_ui_free_string(std::ptr::dangling::<u8>(), 0) };
        assert_eq!(status, StatusCode::Ok);
    }

    #[test]
    fn encode_decode_element_handle_round_trip() {
        let entity_bits: u64 = 42;
        let dom_index: u32 = 7;
        let handle = encode_element_handle(entity_bits, dom_index);
        let (decoded_entity, decoded_dom) = decode_element_handle(handle);
        assert_eq!(decoded_entity, 42);
        assert_eq!(decoded_dom, 7);
    }

    #[test]
    fn encode_decode_element_handle_max_values() {
        let entity_bits: u64 = 0xFFFF_FFFF;
        let dom_index: u32 = 0xFFFF_FFFF;
        let handle = encode_element_handle(entity_bits, dom_index);
        let (decoded_entity, decoded_dom) = decode_element_handle(handle);
        assert_eq!(decoded_entity, 0xFFFF_FFFF);
        assert_eq!(decoded_dom, 0xFFFF_FFFF);
    }

    #[test]
    fn encode_decode_element_handle_zero() {
        let handle = encode_element_handle(0, 0);
        let (entity_index, dom_index) = decode_element_handle(handle);
        assert_eq!(entity_index, 0);
        assert_eq!(dom_index, 0);
    }

    #[test]
    fn encode_element_handle_masks_upper_bits() {
        let entity_bits: u64 = 0x1_0000_0005;
        let handle = encode_element_handle(entity_bits, 3);
        let (decoded_entity, decoded_dom) = decode_element_handle(handle);
        assert_eq!(decoded_entity, 5);
        assert_eq!(decoded_dom, 3);
    }

    #[test]
    fn element_get_pseudo_state_reads_dom_bits() {
        let mut world = setup();
        let (_ffi_entity, entity) = setup_with_canvas(&mut world);
        {
            let store = world
                .get_resource_mut::<acacia_ui::UiDocumentStore>()
                .unwrap();
            let state = store.get_mut(entity).unwrap();
            state.dom.node_mut(1).pseudo_state =
                acacia_ui::PseudoState::HOVER | acacia_ui::PseudoState::ACTIVE;
        }
        set_world_ptr(&mut world as *mut World);

        let handle = encode_element_handle(FfiEntity::from(entity).0, 1);
        let mut state = 0u8;
        let status = unsafe { acacia_ui_element_get_pseudo_state(handle, &mut state) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state, 0x03);

        clear_world_ptr();
    }

    #[test]
    fn ui_events_read_drains_queue() {
        let mut world = setup();
        let entity = world.spawn();
        world
            .get_resource_mut::<acacia_ui::UiEventQueue>()
            .unwrap()
            .push(acacia_ui::UiEvent {
                event_type: acacia_ui::UiEventType::Click,
                canvas: entity,
                dom_index: 2,
                position: [10.0, 20.0],
                delta: [1.0, -1.0],
                button: 1,
            });
        set_world_ptr(&mut world as *mut World);

        let mut out = [FfiUiEvent {
            event_type: 0,
            canvas_entity: 0,
            element_handle: 0,
            x: 0.0,
            y: 0.0,
            dx: 0.0,
            dy: 0.0,
            button: 0,
        }];
        let count = unsafe { acacia_ui_events_read(out.as_mut_ptr(), out.len() as i32) };
        assert_eq!(count, 1);
        assert_eq!(out[0].event_type, 6);
        assert_eq!(out[0].canvas_entity, FfiEntity::from(entity).0);
        assert_eq!(
            out[0].element_handle,
            encode_element_handle(FfiEntity::from(entity).0, 2)
        );
        assert_eq!((out[0].x, out[0].y), (10.0, 20.0));
        assert_eq!((out[0].dx, out[0].dy), (1.0, -1.0));
        assert_eq!(out[0].button, 1);
        assert_eq!(
            unsafe { acacia_ui_events_read(out.as_mut_ptr(), out.len() as i32) },
            0
        );

        clear_world_ptr();
    }

    #[test]
    fn canvas_get_no_world() {
        clear_world_ptr();
        let mut out = default_ffi_canvas();
        let status = unsafe { acacia_ui_canvas_get(FfiEntity(1), &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn canvas_get_null_ptr() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_ui_canvas_get(FfiEntity(1), std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn canvas_add_get_set_round_trips_target_camera() {
        let mut world = setup();
        world.register_component::<acacia_render2d::Camera2D>("Camera2D");
        let mut camera_targets = acacia_render::CameraViewportProviders::new();
        camera_targets.register_target_validator(|world, target| {
            world
                .get_component::<acacia_render2d::Camera2D>(target)
                .is_some()
        });
        world.insert_resource(camera_targets);
        set_world_ptr(&mut world as *mut World);

        let canvas_entity = world.spawn();
        let camera_entity = world.spawn();
        world.add_component(camera_entity, acacia_render2d::Camera2D::default());

        let mut data = default_ffi_canvas();
        data.document_id = [3; 16];
        data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::ScreenSpaceCamera);
        data.sort_order = 7;
        data.target_camera = FfiEntity::from(camera_entity).0;

        let status = unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas_entity), &data) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = default_ffi_canvas();
        let status = unsafe { acacia_ui_canvas_get(FfiEntity::from(canvas_entity), &mut out) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.target_camera, FfiEntity::from(camera_entity).0);
        assert_eq!(out.sort_order, 7);

        data.target_camera = 0;
        let status = unsafe { acacia_ui_canvas_set(FfiEntity::from(canvas_entity), &data) };
        assert_eq!(status, StatusCode::InvalidArgument);

        data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::ScreenSpaceOverlay);
        let status = unsafe { acacia_ui_canvas_set(FfiEntity::from(canvas_entity), &data) };
        assert_eq!(status, StatusCode::Ok);

        let status = unsafe { acacia_ui_canvas_get(FfiEntity::from(canvas_entity), &mut out) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.target_camera, 0);

        clear_world_ptr();
    }

    #[test]
    fn canvas_add_rejects_screen_space_camera_without_target_camera() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let canvas_entity = world.spawn();
        let mut data = default_ffi_canvas();
        data.document_id = [4; 16];
        data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::ScreenSpaceCamera);

        let status = unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas_entity), &data) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn canvas_add_rejects_world_space_without_world_placement() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let canvas_entity = world.spawn();
        let mut data = default_ffi_canvas();
        data.document_id = [5; 16];
        data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::WorldSpace);

        let status = unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas_entity), &data) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn canvas_add_loads_document_through_asset_server() {
        let mut world = setup();
        let mut server = acacia_loader::AssetServer::new();
        server.register_loader(acacia_ui::UIDocumentLoader);
        let document_id = acacia_core::AssetId::new();
        let loaded = server.load_from_bytes::<acacia_ui::UIDocument>(
            document_id,
            b"<html><body><div id=\"loaded\">hi</div></body></html>",
        );
        assert!(loaded.get().is_some());
        world.insert_resource(server);
        set_world_ptr(&mut world as *mut World);

        let canvas_entity = world.spawn();
        let mut data = default_ffi_canvas();
        data.document_id = *document_id.uuid().as_bytes();

        let status = unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas_entity), &data) };
        assert_eq!(status, StatusCode::Ok);

        let canvas = world
            .get_component::<acacia_ui::UICanvas>(canvas_entity)
            .expect("canvas should be added");
        assert!(
            canvas.document.get().is_some(),
            "managed UICanvas document handles should use the AssetServer handle"
        );

        clear_world_ptr();
    }

    #[test]
    fn canvas_remove_no_component() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let e = world.spawn();
        let ffi_e = FfiEntity::from(e);
        let status = unsafe { acacia_ui_canvas_remove(ffi_e) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn canvas_set_markup_replaces_dom_and_queues_lifecycle_events() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);
        let markup = br#"<Panel><Button id="save">Save</Button></Panel>"#;
        let status =
            unsafe { acacia_ui_canvas_set_markup(ffi_e, markup.as_ptr(), markup.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let selector = b"#save";
        let mut handle: u64 = 0;
        let status = unsafe {
            acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(handle, 0);

        let mut out = [FfiUiEvent {
            event_type: 0,
            canvas_entity: 0,
            element_handle: 0,
            x: 0.0,
            y: 0.0,
            dx: 0.0,
            dy: 0.0,
            button: 0,
        }; 4];
        let count = unsafe { acacia_ui_events_read(out.as_mut_ptr(), out.len() as i32) };
        assert_eq!(count, 2);
        assert_eq!(out[0].event_type, acacia_ui::UiEventType::Unmounted as u8);
        assert_eq!(out[1].event_type, acacia_ui::UiEventType::Mounted as u8);

        clear_world_ptr();
    }

    #[test]
    fn query_selector_finds_element() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);

        let selector = b"#main";
        let mut handle: u64 = 0;
        let status = unsafe {
            acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(handle, 0);

        let (_, dom_index) = decode_element_handle(handle);
        assert_eq!(dom_index, 1);

        clear_world_ptr();
    }

    #[test]
    fn query_selector_no_match() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);

        let selector = b"#nonexistent";
        let mut handle: u64 = 0;
        let status = unsafe {
            acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle)
        };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn get_text_returns_content() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);

        let selector = b"div";
        let mut handle: u64 = 0;
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

        let mut ptr: *const u8 = std::ptr::null();
        let mut len: i32 = 0;
        let status = unsafe { acacia_ui_element_get_text(handle, &mut ptr, &mut len) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(len, 5);

        let text =
            unsafe { std::str::from_utf8(std::slice::from_raw_parts(ptr, len as usize)).unwrap() };
        assert_eq!(text, "Hello");

        unsafe { acacia_ui_free_string(ptr, len) };

        clear_world_ptr();
    }

    #[test]
    fn set_text_updates_content() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);

        let selector = b"div";
        let mut handle: u64 = 0;
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

        let new_text = b"Updated";
        let status =
            unsafe { acacia_ui_element_set_text(handle, new_text.as_ptr(), new_text.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let mut ptr: *const u8 = std::ptr::null();
        let mut len: i32 = 0;
        let status = unsafe { acacia_ui_element_get_text(handle, &mut ptr, &mut len) };
        assert_eq!(status, StatusCode::Ok);

        let text =
            unsafe { std::str::from_utf8(std::slice::from_raw_parts(ptr, len as usize)).unwrap() };
        assert_eq!(text, "Updated");

        unsafe { acacia_ui_free_string(ptr, len) };

        clear_world_ptr();
    }

    #[test]
    fn set_text_same_value_does_not_dirty_dom() {
        let mut world = setup();
        let (ffi_e, entity) = setup_with_canvas(&mut world);
        set_world_ptr(&mut world as *mut World);

        let handle = query_div_handle(ffi_e);
        clear_dom_dirty(&mut world, entity);

        let text = b"Hello";
        let status =
            unsafe { acacia_ui_element_set_text(handle, text.as_ptr(), text.len() as i32) };
        assert_eq!(status, StatusCode::Ok);
        assert!(node_dirty(&world, entity, 1).is_empty());

        clear_world_ptr();
    }

    #[test]
    fn set_text_accepts_empty_null_pointer() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _entity) = setup_with_canvas(&mut world);

        let selector = b"div";
        let mut handle: u64 = 0;
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

        let status = unsafe { acacia_ui_element_set_text(handle, std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::Ok);

        let mut ptr: *const u8 = std::ptr::null();
        let mut len: i32 = -1;
        let status = unsafe { acacia_ui_element_get_text(handle, &mut ptr, &mut len) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            len, 0,
            "empty text should be accepted from managed fixed empty arrays"
        );

        clear_world_ptr();
    }

    #[test]
    fn add_and_has_class() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);

        let selector = b"div";
        let mut handle: u64 = 0;
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

        let class = b"highlight";
        let status =
            unsafe { acacia_ui_element_add_class(handle, class.as_ptr(), class.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let mut result: u8 = 0;
        let status = unsafe {
            acacia_ui_element_has_class(handle, class.as_ptr(), class.len() as i32, &mut result)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(result, 1);

        clear_world_ptr();
    }

    #[test]
    fn remove_class() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);

        let selector = b"div";
        let mut handle: u64 = 0;
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

        let class = b"active";
        let mut result: u8 = 0;
        unsafe {
            acacia_ui_element_has_class(handle, class.as_ptr(), class.len() as i32, &mut result)
        };
        assert_eq!(result, 1);

        let status =
            unsafe { acacia_ui_element_remove_class(handle, class.as_ptr(), class.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let mut result2: u8 = 0;
        unsafe {
            acacia_ui_element_has_class(handle, class.as_ptr(), class.len() as i32, &mut result2)
        };
        assert_eq!(result2, 0);

        clear_world_ptr();
    }

    #[test]
    fn add_existing_class_does_not_dirty_dom() {
        let mut world = setup();
        let (ffi_e, entity) = setup_with_canvas(&mut world);
        set_world_ptr(&mut world as *mut World);

        let handle = query_div_handle(ffi_e);
        let class = b"highlight";
        let status =
            unsafe { acacia_ui_element_add_class(handle, class.as_ptr(), class.len() as i32) };
        assert_eq!(status, StatusCode::Ok);
        clear_dom_dirty(&mut world, entity);

        let status =
            unsafe { acacia_ui_element_add_class(handle, class.as_ptr(), class.len() as i32) };
        assert_eq!(status, StatusCode::Ok);
        assert!(node_dirty(&world, entity, 1).is_empty());

        clear_world_ptr();
    }

    #[test]
    fn remove_missing_class_does_not_dirty_dom() {
        let mut world = setup();
        let (ffi_e, entity) = setup_with_canvas(&mut world);
        set_world_ptr(&mut world as *mut World);

        let handle = query_div_handle(ffi_e);
        clear_dom_dirty(&mut world, entity);

        let class = b"missing";
        let status =
            unsafe { acacia_ui_element_remove_class(handle, class.as_ptr(), class.len() as i32) };
        assert_eq!(status, StatusCode::Ok);
        assert!(node_dirty(&world, entity, 1).is_empty());

        clear_world_ptr();
    }

    #[test]
    fn set_and_get_attribute() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);

        let selector = b"div";
        let mut handle: u64 = 0;
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

        let name = b"data-value";
        let value = b"42";
        let status = unsafe {
            acacia_ui_element_set_attribute(
                handle,
                name.as_ptr(),
                name.len() as i32,
                value.as_ptr(),
                value.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut ptr: *const u8 = std::ptr::null();
        let mut len: i32 = 0;
        let status = unsafe {
            acacia_ui_element_get_attribute(
                handle,
                name.as_ptr(),
                name.len() as i32,
                &mut ptr,
                &mut len,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let val =
            unsafe { std::str::from_utf8(std::slice::from_raw_parts(ptr, len as usize)).unwrap() };
        assert_eq!(val, "42");

        unsafe { acacia_ui_free_string(ptr, len) };

        clear_world_ptr();
    }

    #[test]
    fn set_attribute_same_value_does_not_dirty_dom() {
        let mut world = setup();
        let (ffi_e, entity) = setup_with_canvas(&mut world);
        set_world_ptr(&mut world as *mut World);

        let handle = query_div_handle(ffi_e);
        let name = b"class";
        let value = b"primary disabled";
        let status = unsafe {
            acacia_ui_element_set_attribute(
                handle,
                name.as_ptr(),
                name.len() as i32,
                value.as_ptr(),
                value.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        clear_dom_dirty(&mut world, entity);

        let status = unsafe {
            acacia_ui_element_set_attribute(
                handle,
                name.as_ptr(),
                name.len() as i32,
                value.as_ptr(),
                value.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(node_dirty(&world, entity, 1).is_empty());

        clear_world_ptr();
    }

    #[test]
    fn set_class_attribute_updates_selector_classes() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);

        let selector = b"div";
        let mut handle: u64 = 0;
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

        let name = b"class";
        let value = b"primary disabled";
        let status = unsafe {
            acacia_ui_element_set_attribute(
                handle,
                name.as_ptr(),
                name.len() as i32,
                value.as_ptr(),
                value.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let active = b"active";
        let primary = b"primary";
        let mut active_result: u8 = 1;
        let mut primary_result: u8 = 0;
        unsafe {
            acacia_ui_element_has_class(
                handle,
                active.as_ptr(),
                active.len() as i32,
                &mut active_result,
            )
        };
        unsafe {
            acacia_ui_element_has_class(
                handle,
                primary.as_ptr(),
                primary.len() as i32,
                &mut primary_result,
            )
        };

        assert_eq!(active_result, 0);
        assert_eq!(primary_result, 1);

        clear_world_ptr();
    }

    #[test]
    fn set_and_get_style() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);

        let selector = b"div";
        let mut handle: u64 = 0;
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

        let prop = b"color";
        let val = b"red";
        let status = unsafe {
            acacia_ui_element_set_style(
                handle,
                prop.as_ptr(),
                prop.len() as i32,
                val.as_ptr(),
                val.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut ptr: *const u8 = std::ptr::null();
        let mut len: i32 = 0;
        let status = unsafe {
            acacia_ui_element_get_style(
                handle,
                prop.as_ptr(),
                prop.len() as i32,
                &mut ptr,
                &mut len,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let result =
            unsafe { std::str::from_utf8(std::slice::from_raw_parts(ptr, len as usize)).unwrap() };
        assert_eq!(result, "red");

        unsafe { acacia_ui_free_string(ptr, len) };

        clear_world_ptr();
    }

    #[test]
    fn get_missing_style_writes_empty_output() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let (ffi_e, _) = setup_with_canvas(&mut world);

        let selector = b"div";
        let mut handle: u64 = 0;
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

        let prop = b"background-color";
        let mut ptr: *const u8 = std::ptr::dangling();
        let mut len: i32 = 123;
        let status = unsafe {
            acacia_ui_element_get_style(
                handle,
                prop.as_ptr(),
                prop.len() as i32,
                &mut ptr,
                &mut len,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(len, 0);

        clear_world_ptr();
    }

    #[test]
    fn set_style_same_value_does_not_dirty_dom() {
        let mut world = setup();
        let (ffi_e, entity) = setup_with_canvas(&mut world);
        set_world_ptr(&mut world as *mut World);

        let handle = query_div_handle(ffi_e);
        let prop = b"color";
        let value = b"red";
        let status = unsafe {
            acacia_ui_element_set_style(
                handle,
                prop.as_ptr(),
                prop.len() as i32,
                value.as_ptr(),
                value.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        clear_dom_dirty(&mut world, entity);

        let status = unsafe {
            acacia_ui_element_set_style(
                handle,
                prop.as_ptr(),
                prop.len() as i32,
                value.as_ptr(),
                value.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(node_dirty(&world, entity, 1).is_empty());

        clear_world_ptr();
    }
}

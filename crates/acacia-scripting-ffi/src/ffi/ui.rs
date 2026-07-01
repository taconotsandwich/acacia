use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

use acacia_ui_layout::DirtyFlags;

#[path = "ui/helpers.rs"]
mod helpers;

use helpers::{
    decode_element_handle, encode_element_handle, find_canvas_entity, optional_entity_to_bits,
    push_ui_event, read_str, remove_node_attribute, render_mode_to_u8, scale_mode_to_u8,
    screen_match_mode_to_u8, set_node_attribute, sync_class_attribute, u8_to_render_mode,
    u8_to_scale_mode, u8_to_screen_match_mode, ui_document_handle, validate_canvas_world_settings,
    validate_screen_space_camera_target, validate_target_camera, validate_target_window,
    validate_world_placement, validate_world_space_placement, write_string_out,
};
pub use helpers::{FfiUiCanvas, FfiUiEvent};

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
#[path = "ui/tests.rs"]
mod tests;

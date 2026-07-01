use super::super::*;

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

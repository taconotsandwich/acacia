use super::*;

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

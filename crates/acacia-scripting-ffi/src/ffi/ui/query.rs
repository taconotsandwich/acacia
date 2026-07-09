use super::*;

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

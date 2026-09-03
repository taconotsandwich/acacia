use super::*;

fn mounted_state(
    world: &acacia_ecs::World,
    canvas: acacia_core::Entity,
) -> Result<acacia_ecs::Borrow<'_, acacia_ui::MountedUiInstance>, StatusCode> {
    if !world.is_alive(canvas) {
        set_last_error("canvas entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if world.get_component::<acacia_ui::UICanvas>(canvas).is_none() {
        set_last_error("entity has no UICanvas");
        return Err(StatusCode::ComponentNotFound);
    }
    let store = world
        .get_resource::<acacia_ui::UiDocumentStore>()
        .ok_or_else(|| {
            set_last_error("UICanvas document is not mounted");
            StatusCode::ComponentNotFound
        })?;
    if store.get(canvas).is_none() {
        set_last_error("UICanvas document is not mounted");
        return Err(StatusCode::ComponentNotFound);
    }
    Ok(acacia_ecs::Borrow::map(store, |store| {
        store.get(canvas).expect("canvas presence checked above")
    }))
}

fn mounted_state_mut(
    world: &mut acacia_ecs::World,
    canvas: acacia_core::Entity,
) -> Result<&mut acacia_ui::MountedUiInstance, StatusCode> {
    if !world.is_alive(canvas) {
        set_last_error("canvas entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if world.get_component::<acacia_ui::UICanvas>(canvas).is_none() {
        set_last_error("entity has no UICanvas");
        return Err(StatusCode::ComponentNotFound);
    }
    world
        .get_resource_mut::<acacia_ui::UiDocumentStore>()
        .and_then(|store| store.get_mut(canvas))
        .ok_or_else(|| {
            set_last_error("UICanvas document is not mounted");
            StatusCode::ComponentNotFound
        })
}

fn read_element_id(ptr: *const u8, len: i32) -> Result<String, StatusCode> {
    let value = unsafe { read_utf8(ptr, len, "UI element id") }?;
    if value.trim().is_empty() {
        set_last_error("UI element id must not be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(value)
}

fn missing_element(element_id: &str) -> StatusCode {
    set_last_error(&format!(
        "mounted UI document has no authored element id `{element_id}`"
    ));
    StatusCode::InvalidHandle
}

#[no_mangle]
pub extern "C" fn acacia_ui_presentation_is_mounted(canvas_entity: FfiEntity) -> u8 {
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        u8::from(
            world.is_alive(canvas)
                && world.get_component::<acacia_ui::UICanvas>(canvas).is_some()
                && world
                    .get_resource::<acacia_ui::UiDocumentStore>()
                    .is_some_and(|store| store.get(canvas).is_some()),
        )
    })
    .unwrap_or(0)
}

/// # Safety
///
/// String pointers must be valid for their declared lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_set_text(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    value_ptr: *const u8,
    value_len: i32,
) -> StatusCode {
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let value = match unsafe { read_utf8(value_ptr, value_len, "UI text") } {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state_mut(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        match acacia_ui::set_presentation_text(state, &element_id, &value) {
            Ok(_) => StatusCode::Ok,
            Err(acacia_ui::UiPresentationRefusal::UnknownElement) => missing_element(&element_id),
            Err(_) => {
                set_last_error(&format!(
                    "`{element_id}` holds no writable text slot: it has element children or several authored text runs"
                ));
                StatusCode::InvalidArgument
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
///
/// String pointers must be valid for their declared lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_set_style(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    property: u32,
    value_ptr: *const u8,
    value_len: i32,
) -> StatusCode {
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let property = acacia_ui::UiPropertyId::new(property);
    let value = match unsafe { read_utf8(value_ptr, value_len, "UI style value") } {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state_mut(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        match acacia_ui::set_presentation_style(state, &element_id, property, &value) {
            Ok(_) => StatusCode::Ok,
            Err(acacia_ui::UiPresentationRefusal::UnknownElement) => missing_element(&element_id),
            Err(acacia_ui::UiPresentationRefusal::NotALonghand) => {
                set_last_error(&format!(
                    "`{}` is not a canonical style longhand identifier",
                    property.get()
                ));
                StatusCode::InvalidArgument
            }
            Err(acacia_ui::UiPresentationRefusal::UnsupportedValue) => {
                set_last_error(&format!(
                    "`{value}` is not a value style longhand `{}` accepts",
                    property.get()
                ));
                StatusCode::InvalidArgument
            }
            Err(acacia_ui::UiPresentationRefusal::NotWritableText) => {
                set_last_error("a style write never targets a text slot");
                StatusCode::InternalError
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
///
/// String pointers must be valid for their declared lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_set_class(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    class_ptr: *const u8,
    class_len: i32,
    enabled: u8,
) -> StatusCode {
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let class_name = match unsafe { read_utf8(class_ptr, class_len, "UI class") } {
        Ok(value) if !value.trim().is_empty() => value,
        Ok(_) => {
            set_last_error("UI class must not be empty");
            return StatusCode::InvalidArgument;
        }
        Err(status) => return status,
    };
    if enabled > 1 {
        set_last_error("UI class enabled flag must be 0 or 1");
        return StatusCode::InvalidArgument;
    }
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state_mut(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        match acacia_ui::set_presentation_class(state, &element_id, &class_name, enabled != 0) {
            Ok(_) => StatusCode::Ok,
            Err(_) => missing_element(&element_id),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Read one canvas's retained semantic actions from `cursor` as an
/// `ActionBatch` wire message.
///
/// The read never drains: every language surface reads the same records with
/// its own cursor. The batch reports the cursor to resume from, and a cursor
/// that has fallen out of retention comes back as an explicit read error
/// inside the batch rather than as silence.
///
/// Returns the number of bytes written, `-(required byte length)` when
/// `out_capacity` is too small to hold the message (nothing is written and
/// the caller should retry with a buffer that size), or `-1` on failure. The
/// smallest possible batch is larger than one byte, so `-1` is never a length.
///
/// # Safety
///
/// `out_message` must point to `out_capacity` writable bytes when the capacity
/// is greater than zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_actions_read(
    canvas_entity: FfiEntity,
    cursor: u64,
    out_message: *mut u8,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 || (out_capacity > 0 && out_message.is_null()) {
        set_last_error("invalid UI action message output buffer");
        return -1;
    }
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        // Deliberately not gated on the canvas still being mounted: the last
        // action a canvas publishes is its own `Unmounted`, and a consumer has
        // to be able to read it.
        let Some(stream) = world.get_resource::<acacia_ui::UiActionStream>() else {
            set_last_error("UI action stream is unavailable");
            return -1;
        };
        let message = match stream.read(acacia_ui::UiActionCursor::new(cursor), Some(canvas)) {
            Ok(message) => message,
            Err(error) => {
                set_last_error(&format!("UI action read failed: {error}"));
                return -1;
            }
        };
        let Ok(len) = i32::try_from(message.len()) else {
            set_last_error("UI action batch is larger than the FFI can report");
            return -1;
        };
        if len > out_capacity {
            return -len;
        }
        unsafe {
            core::ptr::copy_nonoverlapping(message.as_ptr(), out_message, message.len());
        }
        len
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        -1
    })
}

/// # Safety
///
/// Output pointers must be valid and writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_hit_test_window(
    canvas_entity: FfiEntity,
    x: f32,
    y: f32,
    out_hit: *mut u8,
    out_action_id: *mut u32,
) -> StatusCode {
    if out_hit.is_null() || out_action_id.is_null() || !x.is_finite() || !y.is_finite() {
        set_last_error("invalid UI hit-test arguments");
        return StatusCode::InvalidArgument;
    }
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let hit = acacia_ui::hit_test_canvas_from_window(world, &state, [x, y]);
        let action_id = hit
            .and_then(|node| acacia_ui::action_id_for_node(state.dom(), node))
            .map_or(0, |action| action.get());
        unsafe {
            *out_hit = u8::from(hit.is_some());
            *out_action_id = action_id;
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

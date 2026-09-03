use super::*;

/// The checks every entry point makes before it looks at a document: the
/// entity is alive, and it is a canvas.
pub(super) fn validate_canvas(
    world: &acacia_ecs::World,
    canvas: acacia_core::Entity,
) -> Result<(), StatusCode> {
    if !world.is_alive(canvas) {
        set_last_error("canvas entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if world.get_component::<acacia_ui::UICanvas>(canvas).is_none() {
        set_last_error("entity has no UICanvas");
        return Err(StatusCode::ComponentNotFound);
    }
    Ok(())
}

/// Report a canvas that carries no mounted document.
pub(super) fn unmounted() -> StatusCode {
    set_last_error("UICanvas document is not mounted");
    StatusCode::ComponentNotFound
}

pub(super) fn mounted_state(
    world: &acacia_ecs::World,
    canvas: acacia_core::Entity,
) -> Result<acacia_ecs::Borrow<'_, acacia_ui::MountedUiInstance>, StatusCode> {
    validate_canvas(world, canvas)?;
    let store = world
        .get_resource::<acacia_ui::UiDocumentStore>()
        .ok_or_else(unmounted)?;
    if store.get(canvas).is_none() {
        return Err(unmounted());
    }
    Ok(acacia_ecs::Borrow::map(store, |store| {
        store.get(canvas).expect("canvas presence checked above")
    }))
}

pub(super) fn mounted_state_mut(
    world: &mut acacia_ecs::World,
    canvas: acacia_core::Entity,
) -> Result<&mut acacia_ui::MountedUiInstance, StatusCode> {
    validate_canvas(world, canvas)?;
    world
        .get_resource_mut::<acacia_ui::UiDocumentStore>()
        .and_then(|store| store.get_mut(canvas))
        .ok_or_else(unmounted)
}

pub(super) fn read_element_id(ptr: *const u8, len: i32) -> Result<String, StatusCode> {
    let value = unsafe { read_utf8(ptr, len, "UI element id") }?;
    if value.trim().is_empty() {
        set_last_error("UI element id must not be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(value)
}

pub(super) fn missing_element(element_id: &str) -> StatusCode {
    set_last_error(&format!(
        "mounted UI document has no authored element id `{element_id}`"
    ));
    StatusCode::InvalidHandle
}

/// The identity of the authored element, or the status saying it names none.
/// Read one custom state name, which is never blank: a state with no name is
/// a state nothing can select on.
fn read_state_name(ptr: *const u8, len: i32) -> Result<String, StatusCode> {
    let value = unsafe { read_utf8(ptr, len, "UI state name") }?;
    if value.trim().is_empty() {
        set_last_error("UI state name must not be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(value)
}

pub(super) fn element_of(
    state: &acacia_ui::MountedUiInstance,
    element_id: &str,
) -> Result<acacia_ui::UiElementId, StatusCode> {
    state
        .element_handle(element_id)
        .ok_or_else(|| missing_element(element_id))
}

/// Report a refused command. A refusal about the element's identity is the
/// same "no such element" every other entry point reports; a refusal about the
/// facet says which facet and why, from the closed error set.
pub(super) fn refused(
    element_id: &str,
    facet: &str,
    error: acacia_ui::UiCommandError,
) -> StatusCode {
    match error {
        acacia_ui::UiCommandError::UnknownElement | acacia_ui::UiCommandError::StaleGeneration => {
            missing_element(element_id)
        }
        error => {
            set_last_error(&format!(
                "`{element_id}` refused the {facet} command: {error:?}"
            ));
            StatusCode::InvalidArgument
        }
    }
}

/// Read one boolean flag argument, which is zero or one and nothing else.
pub(super) fn read_flag(name: &str, value: u8) -> Result<bool, StatusCode> {
    if value > 1 {
        set_last_error(&format!("UI {name} flag must be 0 or 1"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(value != 0)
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
        let element = match element_of(state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match acacia_ui::set_presentation_text(state, element, &value) {
            Ok(_) => StatusCode::Ok,
            Err(error) => refused(&element_id, "text", error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Borrow `len` bytes at `ptr` as a slice, treating an empty run as no bytes
/// rather than as a null argument.
///
/// # Safety
///
/// `ptr` must be valid for `len` bytes when `len` is greater than zero.
unsafe fn read_slice<'a>(ptr: *const u8, len: i32, label: &str) -> Result<&'a [u8], StatusCode> {
    if len < 0 {
        set_last_error(&format!("{label} length must not be negative"));
        return Err(StatusCode::InvalidArgument);
    }
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        set_last_error(&format!("{label} pointer is null"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(unsafe { std::slice::from_raw_parts(ptr, len as usize) })
}

/// Report a refused style write, telling the identifier apart from the value.
fn refused_style(
    element_id: &str,
    property: acacia_ui::UiPropertyId,
    error: acacia_ui::UiCommandError,
) -> StatusCode {
    match error {
        // The identifier and the value are refused apart: one says the
        // longhand does not exist, the other that this longhand's own row
        // does not take that value.
        acacia_ui::UiCommandError::PropertyNotWritable => {
            set_last_error(&format!(
                "`{}` is not a canonical style longhand identifier",
                property.get()
            ));
            StatusCode::InvalidArgument
        }
        acacia_ui::UiCommandError::WrongValueKind => {
            set_last_error(&format!(
                "that value is not one style longhand `{}` accepts",
                property.get()
            ));
            StatusCode::InvalidArgument
        }
        error => refused(element_id, "style", error),
    }
}

/// Write one canonical longhand on an element as typed data.
///
/// `value` is one `UiStyleValue` record in its wire encoding and `arena` holds
/// the bytes any reference in it points into. No CSS is parsed here: the
/// longhand's registry row decides which payload kinds and which keywords it
/// takes, and anything else is refused.
///
/// # Safety
///
/// Pointers must be valid for their declared lengths.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_ui_presentation_set_style(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    property: u32,
    value_ptr: *const u8,
    value_len: i32,
    arena_ptr: *const u8,
    arena_len: i32,
) -> StatusCode {
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let property = acacia_ui::UiPropertyId::new(property);
    let encoded = match unsafe { read_slice(value_ptr, value_len, "UI style value") } {
        Ok(bytes) => bytes,
        Err(status) => return status,
    };
    let arena = match unsafe { read_slice(arena_ptr, arena_len, "UI style value arena") } {
        Ok(bytes) => bytes,
        Err(status) => return status,
    };
    let value = match <acacia_ui::UiStyleValue as acacia_ui::AbiType>::abi_read(encoded) {
        Ok(value) => value,
        Err(error) => {
            set_last_error(&format!(
                "UI style value is not a canonical record: {error}"
            ));
            return StatusCode::InvalidArgument;
        }
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state_mut(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match acacia_ui::set_presentation_style(state, element, property, &value, arena) {
            Ok(_) => StatusCode::Ok,
            Err(error) => refused_style(&element_id, property, error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Clear one canonical longhand's runtime override, handing that longhand back
/// to the cascade.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_clear_style(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    property: u32,
) -> StatusCode {
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let property = acacia_ui::UiPropertyId::new(property);
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state_mut(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match acacia_ui::clear_presentation_style(state, element, property) {
            Ok(_) => StatusCode::Ok,
            Err(error) => refused_style(&element_id, property, error),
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
        let element = match element_of(state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match acacia_ui::set_presentation_class(state, element, &class_name, enabled != 0) {
            Ok(_) => StatusCode::Ok,
            Err(error) => refused(&element_id, "class", error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Set or clear one custom presentation state on an element.
///
/// The name is interned once, so the identifier this writes is the one
/// `:state(name)` matches on and the one a read of the same name asks about.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_set_state(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    state_ptr: *const u8,
    state_len: i32,
    enabled: u8,
) -> StatusCode {
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let state_name = match read_state_name(state_ptr, state_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let enabled = match read_flag("state enabled", enabled) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state_mut(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match acacia_ui::set_presentation_state(state, element, &state_name, enabled) {
            Ok(_) => StatusCode::Ok,
            Err(error) => refused(&element_id, "state", error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Report whether one custom presentation state is set on an element.
///
/// A name nothing has interned yet is a state no element can have, so it
/// answers `false` rather than interning it: reading is not how a state comes
/// into being.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths, and `out_enabled`
/// must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_get_state(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    state_ptr: *const u8,
    state_len: i32,
    out_enabled: *mut u8,
) -> StatusCode {
    if out_enabled.is_null() {
        set_last_error("UI state output pointer is null");
        return StatusCode::InvalidArgument;
    }
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let state_name = match read_state_name(state_ptr, state_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(&state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match acacia_ui::presentation_state(&state, element, &state_name) {
            Ok(enabled) => {
                unsafe { *out_enabled = u8::from(enabled) };
                StatusCode::Ok
            }
            Err(error) => refused(&element_id, "state", error),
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

/// Report what a logical window point is over.
///
/// The answer is the canonical hit-test record, read out through the pieces a
/// name-keyed consumer can act on: whether anything was hit, the semantic
/// action id of what was, and the point measured from that element's own box so
/// a drag can be offset by it without converting anything. A point over nothing
/// is an answer, not a failure, and carries the origin for the box that is not
/// there.
///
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
    out_local_x: *mut f32,
    out_local_y: *mut f32,
) -> StatusCode {
    if out_hit.is_null()
        || out_action_id.is_null()
        || out_local_x.is_null()
        || out_local_y.is_null()
        || !x.is_finite()
        || !y.is_finite()
    {
        set_last_error("invalid UI hit-test arguments");
        return StatusCode::InvalidArgument;
    }
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let hit = acacia_ui::presentation_hit_test(world, &state, [x, y]);
        let node = hit
            .element
            .get()
            .and_then(|element| state.resolve(element).ok());
        let action_id = node
            .and_then(|node| acacia_ui::action_id_for_node(state.dom(), node))
            .map_or(0, |action| action.get());
        unsafe {
            *out_hit = u8::from(node.is_some());
            *out_action_id = action_id;
            *out_local_x = hit.local_x;
            *out_local_y = hit.local_y;
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

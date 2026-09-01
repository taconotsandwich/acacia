use super::*;

fn mounted_state(
    world: &acacia_ecs::World,
    canvas: acacia_core::Entity,
) -> Result<acacia_ecs::Borrow<'_, acacia_ui::UICanvasState>, StatusCode> {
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
) -> Result<&mut acacia_ui::UICanvasState, StatusCode> {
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
            Some(_) => StatusCode::Ok,
            None => missing_element(&element_id),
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
            Some(_) => StatusCode::Ok,
            None => missing_element(&element_id),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
///
/// `out_events` must point to `out_capacity` writable event records when the
/// capacity is greater than zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_actions_read(
    canvas_entity: FfiEntity,
    out_events: *mut FfiUiActionEvent,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 || (out_capacity > 0 && out_events.is_null()) {
        set_last_error("invalid UI action event output buffer");
        return -1;
    }
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(_) => return -1,
        };
        let Some(queue) = world.get_resource::<acacia_ui::UiEventQueue>() else {
            set_last_error("UI event queue is unavailable");
            return -1;
        };
        let mut written = 0usize;
        for event in queue.events.iter().filter(|event| event.canvas == canvas) {
            let Some(action_id) = acacia_ui::action_id_for_node(&state.dom, event.dom_index) else {
                continue;
            };
            if written >= out_capacity as usize {
                break;
            }
            unsafe {
                *out_events.add(written) = FfiUiActionEvent {
                    action_id: action_id.get(),
                    kind: event.kind.to_u32(),
                    x: event.position[0],
                    y: event.position[1],
                    dx: event.delta[0],
                    dy: event.delta[1],
                    button: event.button,
                };
            }
            written += 1;
        }
        written as i32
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
            .and_then(|node| acacia_ui::action_id_for_node(&state.dom, node))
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

use super::*;

// ---------------------------------------------------------------------------
// UICanvasMount: a canvas drawn inside another canvas at one of its elements
// ---------------------------------------------------------------------------

/// The mount of a canvas drawn on its own window.
const UNMOUNTED: FfiUiCanvasMount = FfiUiCanvasMount {
    host: 0,
    element_slot: 0,
    element_generation: 0,
};

/// # Safety
///
/// `out_data` must point to a valid, writable `FfiUiCanvasMount`. Must not be
/// null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_canvas_mount_get(
    entity: FfiEntity,
    out_data: *mut FfiUiCanvasMount,
) -> StatusCode {
    if out_data.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Err(status) = require_canvas(world, e) {
            return status;
        }
        let mount = world
            .get_component::<acacia_ui::UICanvasMount>(e)
            .map_or(UNMOUNTED, |mount| FfiUiCanvasMount {
                host: FfiEntity::from(mount.host).0,
                element_slot: mount.element.slot,
                element_generation: mount.element.generation,
            });
        unsafe {
            *out_data = mount;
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

/// Mount the canvas on `entity` at an element of the canvas `host`, or with a
/// `host` of 0 draw it on its own window again. A host that is not a live
/// canvas, a mount that names no element, and a host that is the canvas or is
/// drawn inside it are refused with `InvalidArgument`, leaving the canvas as it
/// was.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiUiCanvasMount`. Must not be
/// null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_canvas_mount_set(
    entity: FfiEntity,
    data: *const FfiUiCanvasMount,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Err(status) = require_canvas(world, e) {
            return status;
        }
        let ffi = unsafe { *data };
        let mount = bits_to_optional_entity(ffi.host).map(|host| acacia_ui::UICanvasMount {
            host,
            element: acacia_ui::UiElementId::new(ffi.element_slot, ffi.element_generation),
        });
        match acacia_ui::set_canvas_mount(world, e, mount) {
            Ok(()) => StatusCode::Ok,
            Err(refusal) => {
                set_last_error(&refusal.to_string());
                StatusCode::InvalidArgument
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

/// Whether `entity` is a live canvas, reporting why when it is not.
fn require_canvas(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if world.get_component::<acacia_ui::UICanvas>(entity).is_none() {
        set_last_error("entity has no UICanvas");
        return Err(StatusCode::ComponentNotFound);
    }
    Ok(())
}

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

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_canvas_mount_get(
    entity: FfiEntity,
    out_data: Out<'_, FfiUiCanvasMount>,
) -> StatusCode {
    if out_data.is_null() {
        return report("out_data", ArgError::Null { len: None });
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
        out_data.write(mount);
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_canvas_mount_set(
    entity: FfiEntity,
    data: In<'_, FfiUiCanvasMount>,
) -> StatusCode {
    let data = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Err(status) = require_canvas(world, e) {
            return status;
        }
        let ffi = data;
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

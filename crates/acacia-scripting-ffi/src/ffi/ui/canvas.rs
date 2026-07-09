use super::*;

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

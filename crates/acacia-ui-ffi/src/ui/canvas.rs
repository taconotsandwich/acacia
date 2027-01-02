use acacia_app::{SortLayer, SortOrder};
use acacia_core::Vector2;
use acacia_ui_mount::engine::UICanvasDocumentHandle;

use super::*;
// ---------------------------------------------------------------------------
// UICanvas CRUD
// ---------------------------------------------------------------------------

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_canvas_get(entity: FfiEntity, out_data: Out<'_, FfiUICanvas>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_data.is_null() {
            return report("out_data", ArgError::Null { len: None });
        }

        let e = acacia_core::Entity::from(entity);
        read_component_or_report::<acacia_ui_mount::UICanvas, _>(e, "entity has no UICanvas", |canvas| {
            let doc_id = *canvas.document_id().id().value().as_bytes();
            let reference_resolution = canvas.reference_resolution();
            let world_size = canvas.world_size();
            out_data.write(FfiUICanvas {
                document_id: doc_id,
                render_mode: render_mode_to_u8(canvas.mode()),
                scale_mode: scale_mode_to_u8(canvas.scale_mode()),
                target_window: canvas.target_window().value(),
                sort_layer: canvas.sort_layer().index(),
                sort_order: canvas.sort_order().value(),
                target_camera: optional_entity_to_bits(canvas.target_camera().map(|camera| camera.entity())),
                world_placement: optional_entity_to_bits(canvas.world_placement().map(|placement| placement.entity())),
                reference_resolution_x: reference_resolution.x,
                reference_resolution_y: reference_resolution.y,
                screen_match_mode: screen_match_mode_to_u8(canvas.screen_match_mode()),
                match_width_or_height: canvas.match_width_or_height(),
                pixels_per_unit: canvas.pixels_per_unit(),
                world_size_x: world_size.x,
                world_size_y: world_size.y,
                depth_test: u8::from(canvas.depth_test()),
                face_camera: u8::from(canvas.face_camera()),
                integer_scale: u8::from(canvas.integer_scale()),
                frame_mode: frame_mode_to_u8(canvas.frame_mode()),
            });
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_canvas_set(entity: FfiEntity, data: In<'_, FfiUICanvas>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let ffi = data;
            let mode = match u8_to_render_mode(ffi.render_mode) {
                Some(m) => m,
                None => {
                    set_last_error("invalid render mode");
                    return StatusCode::InvalidArgument;
                }
            };
            let frame_mode = match u8_to_frame_mode(ffi.frame_mode) {
                Some(m) => m,
                None => {
                    set_last_error("invalid frame mode");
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
            match world.get_component_mut::<acacia_ui_mount::UICanvas>(e) {
                Some(mut canvas) => {
                    canvas.set_document_id_handle(document);
                    canvas.set_mode(mode);
                    canvas.set_frame_mode(frame_mode);
                    canvas.set_scale_mode(scale_mode);
                    canvas.set_target_window(target_window);
                    canvas.set_sort_layer(SortLayer::new(ffi.sort_layer));
                    canvas.set_sort_order(SortOrder::new(ffi.sort_order));
                    canvas.set_target_camera(target_camera);
                    canvas.set_world_placement(world_placement);
                    canvas
                        .set_reference_resolution(Vector2::new(ffi.reference_resolution_x, ffi.reference_resolution_y));
                    canvas.set_screen_match_mode(screen_match_mode);
                    canvas.set_match_width_or_height(ffi.match_width_or_height);
                    canvas.set_integer_scale(ffi.integer_scale != 0);
                    canvas.set_pixels_per_unit(ffi.pixels_per_unit);
                    canvas.set_world_size(Vector2::new(ffi.world_size_x, ffi.world_size_y));
                    canvas.set_depth_test(ffi.depth_test != 0);
                    canvas.set_face_camera(ffi.face_camera != 0);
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_canvas_add(entity: FfiEntity, data: In<'_, FfiUICanvas>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<acacia_ui_mount::UICanvas>(e).is_some() {
                set_last_error("entity already has a UICanvas");
                return StatusCode::AlreadyExists;
            }
            let ffi = data;
            let mode = match u8_to_render_mode(ffi.render_mode) {
                Some(m) => m,
                None => {
                    set_last_error("invalid render mode");
                    return StatusCode::InvalidArgument;
                }
            };
            let frame_mode = match u8_to_frame_mode(ffi.frame_mode) {
                Some(m) => m,
                None => {
                    set_last_error("invalid frame mode");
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
            let canvas = acacia_ui_mount::UICanvas::default()
                .with_document_id_handle(document)
                .with_mode(mode)
                .with_frame_mode(frame_mode)
                .with_scale_mode(scale_mode)
                .with_target_window(target_window)
                .with_sort_layer(SortLayer::new(ffi.sort_layer))
                .with_sort_order(SortOrder::new(ffi.sort_order))
                .with_target_camera(target_camera)
                .with_world_placement(world_placement)
                .with_reference_resolution(Vector2::new(ffi.reference_resolution_x, ffi.reference_resolution_y))
                .with_screen_match_mode(screen_match_mode)
                .with_match_width_or_height(ffi.match_width_or_height)
                .with_integer_scale(ffi.integer_scale != 0)
                .with_pixels_per_unit(ffi.pixels_per_unit)
                .with_world_size(Vector2::new(ffi.world_size_x, ffi.world_size_y))
                .with_depth_test(ffi.depth_test != 0)
                .with_face_camera(ffi.face_camera != 0)
                .with_clock(None);
            world.insert(e, canvas);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_canvas_remove(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            // A mount places the canvas, so the world removes it with the canvas.
            if world.remove_component::<acacia_ui_mount::UICanvas>(e) {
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
    })
}

/// Write the optional explicit clock override on this entity's `UICanvas`
/// (`""` when unset and using the space default).
///
/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when non-empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_canvas_get_clock(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        read_component_or_report::<acacia_ui_mount::UICanvas, _>(e, "entity has no UICanvas", |canvas| {
            // SAFETY: Caller guarantees `out_ptr` points to `out_cap` writable bytes.
            unsafe { acacia_scripting_core::ffi::clock::write_clock_name(canvas.clock(), out_ptr, out_cap, out_len) }
        })
        .unwrap_or_else(|status| status)
    })
}

/// Set or clear (`name_len == 0`) the optional clock override on this entity's `UICanvas`.
///
/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_canvas_set_clock(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let clock = if name_len == 0 {
            None
        } else {
            // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes.
            match unsafe { acacia_scripting_core::ffi::clock::parse_clock_id(name_ptr, name_len) } {
                Ok(clock) => Some(clock),
                Err(status) => return status,
            }
        };
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component_mut::<acacia_ui_mount::UICanvas>(e) {
                Some(mut canvas) => {
                    canvas.set_clock(clock);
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
    })
}

/// Write the resolved effective clock domain name driving this entity's `UICanvas`.
///
/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when non-empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_canvas_get_effective_clock(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        read_component_or_report::<acacia_ui_mount::UICanvas, _>(e, "entity has no UICanvas", |canvas| {
            // SAFETY: Caller guarantees `out_ptr` points to `out_cap` writable bytes.
            unsafe {
                acacia_scripting_core::ffi::clock::write_clock_name(
                    Some(canvas.effective_clock()),
                    out_ptr,
                    out_cap,
                    out_len,
                )
            }
        })
        .unwrap_or_else(|status| status)
    })
}

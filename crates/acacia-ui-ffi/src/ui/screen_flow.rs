use super::*;
use acacia_scripting_core::abi::{ArgError, Out, slice};
use acacia_ui_mount::screen_flow::{UiScreenDescriptor, UiScreenStack};
use acacia_window::WindowId;

fn read_optional_utf8(name: &'static str, ptr: *const u8, len: i32) -> Result<Option<String>, StatusCode> {
    if len == 0 {
        return Ok(None);
    }
    // SAFETY: Caller supplies `ptr` pointing to `len` readable UTF-8 bytes when `len > 0`.
    let bytes = unsafe { slice(ptr, len) }.map_err(|err| report(name, err))?;
    let text = std::str::from_utf8(bytes).map_err(|_| {
        set_last_error(&format!("{name} is not valid UTF-8"));
        StatusCode::InvalidArgument
    })?;
    Ok(Some(text.to_owned()))
}

struct ScreenPushArgs {
    canvas_entity: FfiEntity,
    modal: acacia_scripting_core::FfiBool,
    cancel_pops: acacia_scripting_core::FfiBool,
    manage_visibility: acacia_scripting_core::FfiBool,
    priority: i32,
    context_map: *const u8,
    context_map_len: i32,
    name: *const u8,
    name_len: i32,
}

fn push_or_replace(args: ScreenPushArgs, out_screen_id: Out<'_, u64>, replace: bool) -> StatusCode {
    let ScreenPushArgs {
        canvas_entity,
        modal,
        cancel_pops,
        manage_visibility,
        priority,
        context_map,
        context_map_len,
        name,
        name_len,
    } = args;
    if out_screen_id.is_null() {
        return report("out_screen_id", ArgError::Null { len: None });
    }
    let context_map = match read_optional_utf8("context_map", context_map, context_map_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let name = match read_optional_utf8("name", name, name_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    match with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        if let Err(status) = require_canvas(world, canvas) {
            return status;
        }
        let descriptor = UiScreenDescriptor {
            canvas,
            modal: bool::from(modal),
            cancel_pops: bool::from(cancel_pops),
            context_map,
            priority,
            name,
            manage_visibility: bool::from(manage_visibility),
        };
        let screen_id = if replace {
            UiScreenStack::replace_screen(world, descriptor)
        } else {
            UiScreenStack::push_screen(world, descriptor)
        };
        out_screen_id.write(screen_id);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Push a `UiCanvas` onto its window screen stack, saving underlying focus and seating initial focus.
///
/// # Safety
/// Non-empty `context_map` and `name` buffers must point to valid UTF-8 bytes of the specified lengths.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_screen_push(
    canvas_entity: FfiEntity,
    modal: acacia_scripting_core::FfiBool,
    cancel_pops: acacia_scripting_core::FfiBool,
    manage_visibility: acacia_scripting_core::FfiBool,
    priority: i32,
    context_map: *const u8,
    context_map_len: i32,
    name: *const u8,
    name_len: i32,
    out_screen_id: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        push_or_replace(
            ScreenPushArgs {
                canvas_entity,
                modal,
                cancel_pops,
                manage_visibility,
                priority,
                context_map,
                context_map_len,
                name,
                name_len,
            },
            out_screen_id,
            false,
        )
    })
}

/// Replace the top screen on `canvas_entity`'s window stack (or push when empty).
///
/// # Safety
/// Non-empty `context_map` and `name` buffers must point to valid UTF-8 bytes of the specified lengths.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_screen_replace(
    canvas_entity: FfiEntity,
    modal: acacia_scripting_core::FfiBool,
    cancel_pops: acacia_scripting_core::FfiBool,
    manage_visibility: acacia_scripting_core::FfiBool,
    priority: i32,
    context_map: *const u8,
    context_map_len: i32,
    name: *const u8,
    name_len: i32,
    out_screen_id: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        push_or_replace(
            ScreenPushArgs {
                canvas_entity,
                modal,
                cancel_pops,
                manage_visibility,
                priority,
                context_map,
                context_map_len,
                name,
                name_len,
            },
            out_screen_id,
            true,
        )
    })
}

/// Pop the top screen from `window_id`'s UI screen stack and restore underlying focus.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_screen_pop(window_id: u64, out_popped: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_popped.is_null() {
            return report("out_popped", ArgError::Null { len: None });
        }
        match with_world_mut(|world| {
            let popped = UiScreenStack::pop_screen(world, WindowId(window_id)).is_some();
            out_popped.write(u8::from(popped));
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

/// Read the number of screens currently on `window_id`'s UI screen stack.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_screen_depth(window_id: u64, out_depth: Out<'_, i32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_depth.is_null() {
            return report("out_depth", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let depth = world
                .get_resource::<UiScreenStack>()
                .map_or(0, |stack| stack.depth(WindowId(window_id)));
            out_depth.write(i32::try_from(depth).unwrap_or(i32::MAX));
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

/// Read the top screen's canvas entity and screen id on `window_id`, or zeros when empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_screen_top(
    window_id: u64,
    out_canvas_entity: Out<'_, u64>,
    out_screen_id: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_canvas_entity.is_null() {
            return report("out_canvas_entity", ArgError::Null { len: None });
        }
        if out_screen_id.is_null() {
            return report("out_screen_id", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let (canvas_bits, screen_id) = world
                .get_resource::<UiScreenStack>()
                .and_then(|stack| {
                    stack
                        .top(WindowId(window_id))
                        .map(|entry| (FfiEntity::from(entry.canvas).0, entry.id))
                })
                .unwrap_or((0, 0));
            out_canvas_entity.write(canvas_bits);
            out_screen_id.write(screen_id);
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

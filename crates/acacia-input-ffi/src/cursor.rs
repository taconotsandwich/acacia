use acacia_ffi_abi::{In, copy_truncating, query_out_slice};
use acacia_input::cursor::{CursorError, CursorIcon, CursorMode};
use acacia_input::engine::{
    apply_set_cursor, apply_set_cursor_icon, check_set_cursor, check_set_cursor_icon, check_set_cursor_values,
    clear_cursor_request, withdraw_cursor_picture,
};
use acacia_input::pointer::{PointerCapabilities, UnsupportedPointerOperation};
use acacia_scripting_core::conversions::texture_ref;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{StatusCode, report};

fn pointer_capabilities(world: &acacia_ecs::World) -> PointerCapabilities {
    world
        .get_resource::<PointerCapabilities>()
        .map(|value| *value)
        .unwrap_or_default()
}

/// Tell the script which pointer operation its platform lacks.
fn unsupported(error: UnsupportedPointerOperation) -> StatusCode {
    #[cfg(feature = "window")]
    return acacia_window_ffi::window_error_status(&error.into());
    #[cfg(not(feature = "window"))]
    {
        set_last_error(&error.to_string());
        StatusCode::Unsupported
    }
}

/// Map a [`CursorError`] to the C ABI status code and record it.
fn cursor_error_status(error: CursorError) -> StatusCode {
    #[cfg(feature = "window")]
    return acacia_window_ffi::window_error_status(&error.into());
    #[cfg(not(feature = "window"))]
    {
        set_last_error(&error.to_string());
        match error {
            CursorError::NonFiniteHotspot | CursorError::NoCpuPixels(_) => StatusCode::InvalidArgument,
            CursorError::SoftwareCursorUnsupported
            | CursorError::CustomImagesUnsupported
            | CursorError::RenderingUnavailable => StatusCode::Unsupported,
        }
    }
}

/// The window a script's cursor request is for: the primary one.
fn primary_window() -> u64 {
    #[cfg(feature = "window")]
    let primary_window = acacia_window::PRIMARY_WINDOW_ID.value();
    #[cfg(not(feature = "window"))]
    let primary_window = 0u64;
    primary_window
}

/// The shape numbered `value`, or `None` for a number no shape has.
fn cursor_icon_from_u8(value: u8) -> Option<CursorIcon> {
    CursorIcon::ALL.iter().copied().find(|icon| *icon as u8 == value)
}

/// The cursor rendering mode numbered `value`, or `None` for an unknown number.
fn cursor_mode_from_u8(value: u8) -> Option<CursorMode> {
    match value {
        0 => Some(CursorMode::Auto),
        1 => Some(CursorMode::ForceSoftware),
        _ => None,
    }
}

/// Ensure `CursorState` resource exists, inserting a default if absent.
fn ensure_cursor_state(world: &mut acacia_ecs::world::World) -> acacia_ecs::MutRef<'_, acacia_input::CursorState> {
    if world.get_resource::<acacia_input::CursorState>().is_none() {
        world.insert_resource(acacia_input::CursorState::new());
    }
    world.resource_mut::<acacia_input::CursorState>()
}

/// Set a custom cursor picture from `texture`, which may name a texture asset
/// or a runtime texture. Pass the empty reference to restore the default OS
/// cursor at once.
///
/// The host resolves the reference into a cursor picture when the next frame
/// starts, before window cursors are weighed. A runtime texture must therefore
/// stay alive until the next frame starts (destroying it first falls back to
/// the default cursor with a warning); edits made before the next frame starts
/// reach the cursor, while edits made after it has resolved do not.
///
/// Render texture kinds hold no CPU pixels and are refused with
/// `InvalidArgument`; `ForceSoftware`, a pointer that draws no pictures, and a
/// game without `acacia-rendering` are `Unsupported`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cursor_set(
    texture: In<'_, FfiTextureRef>,
    hotspot_x: f32,
    hotspot_y: f32,
    mode: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let texture = match texture_ref("texture", texture) {
            Ok(texture) => texture,
            Err(status) => return status,
        };
        let Some(cursor_mode) = cursor_mode_from_u8(mode) else {
            set_last_error("invalid cursor mode");
            return StatusCode::InvalidArgument;
        };
        if let Err(error) = check_set_cursor_values(texture, [hotspot_x, hotspot_y], cursor_mode) {
            return cursor_error_status(error);
        }
        match with_world_mut(|world| {
            let resolver_installed = world
                .get_resource::<acacia_input::CursorState>()
                .as_deref()
                .is_some_and(acacia_input::CursorState::has_picture_resolver);
            let checked = match check_set_cursor(
                pointer_capabilities(world),
                resolver_installed,
                texture,
                [hotspot_x, hotspot_y],
                cursor_mode,
            ) {
                Ok(checked) => checked,
                Err(error) => return cursor_error_status(error),
            };
            let primary_window = primary_window();
            let is_clear = checked.is_clear();
            {
                let mut cursor = ensure_cursor_state(world);
                apply_set_cursor(&mut cursor, primary_window, checked);
            }
            if is_clear && let Some(mut input) = world.get_resource_mut::<acacia_input::Input>() {
                clear_cursor_request(&mut input, primary_window);
            }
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

/// Set the shape of the primary window's pointer to the one numbered `icon`
/// in `CursorIcon`. The shape is the script's standing request, in place of
/// the shape or picture it asked for before: it shows from the next time the
/// window's cursor requests are weighed, where a UI element that owns the
/// pointer outranks it, and the default shape withdraws it.
///
/// A number no shape has is `InvalidArgument`; a shape the platform's
/// pointer cannot take is `Unsupported`, and the request before it stands.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cursor_set_icon(icon: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(icon) = cursor_icon_from_u8(icon) else {
            set_last_error("invalid cursor icon");
            return StatusCode::InvalidArgument;
        };
        match with_world_mut(|world| {
            let icon = match check_set_cursor_icon(pointer_capabilities(world), icon) {
                Ok(icon) => icon,
                Err(error) => return unsupported(error),
            };
            if world.get_resource::<acacia_input::Input>().is_none() {
                world.insert_resource(acacia_input::engine::input_new());
            }
            apply_set_cursor_icon(&mut world.resource_mut::<acacia_input::Input>(), primary_window(), icon);
            if world
                .get_resource::<acacia_input::CursorState>()
                .is_some_and(|cursor| !cursor.texture.is_nil() || cursor.is_picture_pending())
            {
                withdraw_cursor_picture(&mut world.resource_mut::<acacia_input::CursorState>(), primary_window());
            }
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

/// Copies the name of the cursor shape numbered `index`, for the managed
/// test suite to hold the C# `CursorIcon` enum against. Returns the required
/// UTF-8 byte count, or zero for a number no shape has.
///
/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_cursor_icon_name(index: i32, out_ptr: *mut u8, out_capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        u8::try_from(index)
            .ok()
            .and_then(cursor_icon_from_u8)
            .map_or(0, |icon| {
                copy_truncating(out, format!("{icon:?}").as_bytes()).required as i32
            })
    })
}

#[cfg(test)]
#[path = "tests/cursor.rs"]
mod tests;

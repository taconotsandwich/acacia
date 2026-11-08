use acacia_scripting_core::abi::{In, Out, copy_exact, query_out_slice, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};
use acacia_window::{
    PRIMARY_WINDOW_ID, PointerCapabilities, WindowCommands, WindowDescriptor, WindowId, Windows,
};

use super::{
    FFI_ERROR_BOOL, bool_from_u8, cursor_lock_from_u8, ensure_window_resources, fullscreen_from_u8,
};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiWindowDescriptor {
    pub title_ptr: *const u8,
    pub title_len: i32,
    pub width: i32,
    pub height: i32,
    pub resizable: u8,
    pub transparent: u8,
    pub decorations: u8,
    pub click_through: u8,
    pub fit_primary_monitor: u8,
    pub always_on_top: u8,
    pub mode: u8,
    pub vsync: u8,
    pub cursor_visible: u8,
    pub cursor_lock_mode: u8,
}

fn descriptor_from_ffi(
    ffi: &FfiWindowDescriptor,
    title: &str,
) -> Result<WindowDescriptor, StatusCode> {
    if title.trim().is_empty() {
        set_last_error("window title must not be empty");
        return Err(StatusCode::InvalidArgument);
    }
    if ffi.width <= 0 || ffi.height <= 0 {
        set_last_error("window size must be greater than zero");
        return Err(StatusCode::InvalidArgument);
    }
    let Some(fullscreen) = fullscreen_from_u8(ffi.mode) else {
        set_last_error("invalid window mode");
        return Err(StatusCode::InvalidArgument);
    };
    let resizable = bool_from_u8(ffi.resizable, "resizable")?;
    let transparent = bool_from_u8(ffi.transparent, "transparent")?;
    let decorations = bool_from_u8(ffi.decorations, "decorations")?;
    let click_through = bool_from_u8(ffi.click_through, "click through")?;
    let fit_primary_monitor = bool_from_u8(ffi.fit_primary_monitor, "fit primary monitor")?;
    let always_on_top = bool_from_u8(ffi.always_on_top, "always on top")?;
    let vsync = bool_from_u8(ffi.vsync, "vsync")?;
    let cursor_visible = bool_from_u8(ffi.cursor_visible, "cursor visible")?;
    let Some(cursor_grab) = cursor_lock_from_u8(ffi.cursor_lock_mode) else {
        set_last_error("invalid cursor lock mode");
        return Err(StatusCode::InvalidArgument);
    };

    Ok(WindowDescriptor {
        title: title.to_owned(),
        width: ffi.width as u32,
        height: ffi.height as u32,
        resizable,
        transparent,
        decorations,
        click_through,
        fit_primary_monitor,
        always_on_top,
        fullscreen,
        vsync,
        cursor_visible,
        cursor_grab,
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_primary_id() -> u64 {
    PRIMARY_WINDOW_ID.0
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_exists(window_id: u64) -> u8 {
    let id = WindowId(window_id);
    match read_resource_optional::<Windows, _>(|windows| u8::from(windows.contains(id))) {
        Some(Some(exists)) => exists,
        Some(None) => u8::from(id == PRIMARY_WINDOW_ID),
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_BOOL
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_windows_count() -> i32 {
    match read_resource_optional::<Windows, _>(|windows| {
        windows.len().min(i32::MAX as usize) as i32
    }) {
        Some(Some(count)) => count,
        Some(None) => 1,
        None => {
            set_last_error("no world pointer set");
            i32::MIN
        }
    }
}

/// # Safety
///
/// When non-null, `out_ids` must point to at least `out_len` writable `u64`
/// values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_windows_get_ids(out_ids: *mut u64, out_len: i32) -> i32 {
    // SAFETY: C# passes `out_ids` as `out_len` writable ids, or null to query the count.
    let out = match unsafe { query_out_slice(out_ids, out_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_ids", err);
            return i32::MIN;
        }
    };

    let ids = match read_resource_optional::<Windows, _>(|windows| {
        windows.ids().map(|id| id.0).collect::<Vec<_>>()
    }) {
        Some(Some(ids)) => ids,
        Some(None) => vec![PRIMARY_WINDOW_ID.0],
        None => {
            set_last_error("no world pointer set");
            return i32::MIN;
        }
    };

    let required = ids.len().min(i32::MAX as usize) as i32;
    if copy_exact(out, &ids).is_complete() {
        required
    } else {
        -required
    }
}

/// # Safety
///
/// When non-null, `descriptor.title_ptr` must span `descriptor.title_len`
/// readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_create(
    descriptor: In<'_, FfiWindowDescriptor>,
    out_window_id: Out<'_, u64>,
) -> StatusCode {
    let out_window_id = match required(out_window_id) {
        Ok(out) => out,
        Err(err) => return report("out_window_id", err),
    };
    let descriptor = match required(descriptor) {
        Ok(descriptor) => descriptor,
        Err(err) => return report("descriptor", err),
    };
    // SAFETY: C# passes `descriptor.title_ptr` as `descriptor.title_len` readable
    // UTF-8 bytes.
    let title = match unsafe { utf8(descriptor.title_ptr, descriptor.title_len) } {
        Ok(title) => title,
        Err(err) => return report("descriptor.title_ptr", err),
    };
    let descriptor = match descriptor_from_ffi(descriptor, title) {
        Ok(descriptor) => descriptor,
        Err(status) => return status,
    };

    with_world_mut(|world| {
        let capabilities = world
            .get_resource::<PointerCapabilities>()
            .map(|value| *value)
            .unwrap_or_default();
        if let Err(error) = descriptor.validate_pointer(capabilities) {
            set_last_error(&error.to_string());
            return StatusCode::Unsupported;
        }
        ensure_window_resources(world);
        let id = world.resource_mut::<Windows>().create(&descriptor);
        if world.get_resource::<WindowCommands>().is_none() {
            world.insert_resource(WindowCommands::default());
        }
        world
            .resource_mut::<WindowCommands>()
            .create_for(id, descriptor);
        out_window_id.write(id.0);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

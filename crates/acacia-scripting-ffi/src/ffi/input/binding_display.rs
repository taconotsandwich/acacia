use super::bindings::{intern, resolve};
use super::names::name;
use acacia_input::{DeviceId, InputProvider, InputResource};
use acacia_scripting_core::FfiInputBindingKey;
use acacia_scripting_core::ffi::access::{read_resource, write_resource};

pub(super) fn display(input: &InputResource, device: Option<DeviceId>, path: &str) -> String {
    device
        .and_then(|device| input.providers.display_name(device, path))
        .map_or_else(
            || {
                path.split_once('/')
                    .map_or("", |(_, control)| control)
                    .to_owned()
            },
            |name| name.into_owned(),
        )
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_display_name(device_id: u32, path: u32) -> u32 {
    write_resource::<InputResource, _>(|input| {
        let Some(path) = name(input, path) else {
            return 0;
        };
        let label = display(input, Some(DeviceId(device_id)), path);
        intern(input, &label)
    })
    .unwrap_or(0)
}

unsafe fn glyph(input: &InputResource, device: DeviceId, path: &str, out: *mut u8) -> u8 {
    let Some(glyph) = input.providers.glyph(device, path) else {
        return 0;
    };
    if out.is_null() {
        return 0;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(glyph.uuid().as_bytes().as_ptr(), out, 16);
    }
    1
}

/// # Safety
/// `out_glyph` points to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_device_glyph(
    device_id: u32,
    path: u32,
    out_glyph: *mut u8,
) -> u8 {
    read_resource::<InputResource, _>(|input| {
        name(input, path).map_or(0, |path| unsafe {
            glyph(input, DeviceId(device_id), path, out_glyph)
        })
    })
    .unwrap_or(0)
}

/// # Safety
/// `key` is readable and `out_glyph` points to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_glyph(
    key: *const FfiInputBindingKey,
    out_glyph: *mut u8,
) -> u8 {
    if key.is_null() {
        return 0;
    }
    read_resource::<InputResource, _>(|input| {
        let slot = resolve(input, unsafe { &*key }).ok()?;
        let device = input.binding_device(&slot).ok()??;
        let path = input.binding_path(&slot).ok()?;
        Some(unsafe { glyph(input, device, path, out_glyph) })
    })
    .ok()
    .flatten()
    .unwrap_or(0)
}

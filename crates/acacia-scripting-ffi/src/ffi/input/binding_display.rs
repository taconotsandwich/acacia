use super::bindings::{intern, resolve};
use super::names::name;
use acacia_input::{DeviceId, InputProvider, InputResource};
use acacia_scripting_core::abi::{IdOut, In, required};
use acacia_scripting_core::ffi::access::{read_resource, write_resource};
use acacia_scripting_core::{FfiInputBindingKey, report};
use std::mem::MaybeUninit;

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

fn glyph(
    input: &InputResource,
    device: DeviceId,
    path: &str,
    out: &mut MaybeUninit<[u8; 16]>,
) -> u8 {
    let Some(glyph) = input.providers.glyph(device, path) else {
        return 0;
    };
    out.write(*glyph.uuid().as_bytes());
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_glyph(device_id: u32, path: u32, out_glyph: IdOut<'_>) -> u8 {
    let out_glyph = match required(out_glyph) {
        Ok(out) => out,
        Err(err) => {
            report("out_glyph", err);
            return 0;
        }
    };
    read_resource::<InputResource, _>(|input| {
        name(input, path).map_or(0, |path| glyph(input, DeviceId(device_id), path, out_glyph))
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_binding_glyph(
    key: In<'_, FfiInputBindingKey>,
    out_glyph: IdOut<'_>,
) -> u8 {
    let key = match required(key) {
        Ok(key) => key,
        Err(err) => {
            report("key", err);
            return 0;
        }
    };
    let out_glyph = match required(out_glyph) {
        Ok(out) => out,
        Err(err) => {
            report("out_glyph", err);
            return 0;
        }
    };
    read_resource::<InputResource, _>(|input| {
        let slot = resolve(input, key).ok()?;
        let device = input.binding_device(&slot).ok()??;
        let path = input.binding_path(&slot).ok()?;
        Some(glyph(input, device, path, out_glyph))
    })
    .ok()
    .flatten()
    .unwrap_or(0)
}

use super::helpers::{decode_str, write_str_to_buffer};
use acacia_input::InputResource;
use acacia_scripting_core::ffi::access::{read_resource, write_resource};

pub(super) fn name(input: &InputResource, id: u32) -> Option<&str> {
    input.interner.resolve(id.checked_sub(1)?)
}

/// # Safety
/// `text_ptr` points to `text_len` UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_intern_name(
    kind: u8,
    text_ptr: *const u8,
    text_len: i32,
) -> u32 {
    let Some(text) = (unsafe { decode_str(text_ptr, text_len) }) else {
        return 0;
    };
    write_resource::<InputResource, _>(|input| {
        let valid = match kind {
            1 => input.layouts().control(text).is_some(),
            2 => input.layouts().get(text).is_some(),
            3 => input
                .layouts()
                .layouts()
                .any(|layout| layout.usage(text).is_some()),
            _ => false,
        };
        if valid {
            input.interner.intern(text).checked_add(1).unwrap_or(0)
        } else {
            0
        }
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_interned_name(
    id: u32,
    part: u8,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    read_resource::<InputResource, _>(|input| {
        let text = name(input, id).unwrap_or_default();
        let text = match part {
            0 => text,
            1 => text.split_once('/').map_or("", |(layout, _)| layout),
            2 => text.split_once('/').map_or("", |(_, control)| control),
            _ => "",
        };
        unsafe { write_str_to_buffer(text, out_ptr, out_capacity) }
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_layout_base(id: u32) -> u32 {
    write_resource::<InputResource, _>(|input| {
        let base = name(input, id)
            .and_then(|name| input.layouts().get(name))
            .and_then(|layout| layout.base())
            .map(|base| base.name().to_owned());
        base.map_or(0, |base| input.interner.intern(&base) + 1)
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_layout_is(id: u32, base: u32) -> u8 {
    read_resource::<InputResource, _>(|input| match (name(input, id), name(input, base)) {
        (Some(layout), Some(base)) => u8::from(input.layouts().is(layout, base)),
        _ => 0,
    })
    .unwrap_or(0)
}

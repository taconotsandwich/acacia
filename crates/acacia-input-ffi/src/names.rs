use acacia_input::InputResource;
use acacia_scripting_core::abi::{copy_truncating, query_out_slice, utf8};
use acacia_scripting_core::ffi::access::{read_resource, write_resource};
use acacia_scripting_core::report;

pub(super) fn name(input: &InputResource, id: u32) -> Option<&str> {
    input.interner.resolve(id.checked_sub(1)?)
}

pub(super) fn intern(input: &mut InputResource, text: &str) -> u32 {
    if text.is_empty() {
        0
    } else {
        input.interner.intern(text) + 1
    }
}

/// # Safety
/// `text_ptr` points to `text_len` readable bytes, or `text_len` is 0.
///
/// A negative `text_len`, or a null `text_ptr` with a nonzero `text_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_intern_name(kind: u8, text_ptr: *const u8, text_len: i32) -> u32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `text_ptr` as `text_len` readable UTF-8 bytes.
        let text = match unsafe { utf8(text_ptr, text_len) } {
            Ok(text) => text,
            Err(err) => {
                report("text_ptr", err);
                return 0;
            }
        };
        write_resource::<InputResource, _>(|input| {
            let valid = match kind {
                1 => input.layouts().control(text).is_some(),
                2 => input.layouts().get(text).is_some(),
                3 => input.layouts().layouts().any(|layout| layout.usage(text).is_some()),
                _ => false,
            };
            if valid {
                input.interner.intern(text).checked_add(1).unwrap_or(0)
            } else {
                0
            }
        })
        .unwrap_or(0)
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_interned_name(id: u32, part: u8, out_ptr: *mut u8, out_capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        read_resource::<InputResource, _>(|input| {
            let text = name(input, id).unwrap_or_default();
            let text = match part {
                0 => text,
                1 => text.split_once('/').map_or("", |(layout, _)| layout),
                2 => text.split_once('/').map_or("", |(_, control)| control),
                _ => "",
            };
            copy_truncating(out, text.as_bytes()).required as i32
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_layout_base(id: u32) -> u32 {
    acacia_scripting_core::abi::guard(|| {
        write_resource::<InputResource, _>(|input| {
            let base = name(input, id)
                .and_then(|name| input.layouts().get(name))
                .and_then(|layout| layout.base())
                .map(|base| base.name().to_owned());
            base.map_or(0, |base| input.interner.intern(&base) + 1)
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_layout_is(id: u32, base: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read_resource::<InputResource, _>(|input| match (name(input, id), name(input, base)) {
            (Some(layout), Some(base)) => u8::from(input.layouts().is(layout, base)),
            _ => 0,
        })
        .unwrap_or(0)
    })
}

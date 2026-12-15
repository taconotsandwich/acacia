use acacia_ecs::layers::{NamedLayers, PhysicsLayerNames, RenderLayerNames, ZoneLayerNames};
use acacia_scripting_core::abi::{ArgError, Out, copy_exact, query_out_slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_resource_or_default;
use acacia_scripting_core::{StatusCode, report};

fn with_layer_names<T>(domain: u8, f: impl FnOnce(&NamedLayers) -> T) -> Option<T> {
    match domain {
        0 => read_resource_or_default(|names: &RenderLayerNames| f(names)),
        1 => read_resource_or_default(|names: &PhysicsLayerNames| f(names)),
        2 => read_resource_or_default(|names: &ZoneLayerNames| f(names)),
        _ => {
            set_last_error("invalid layer namespace");
            None
        }
    }
}

/// Look up a layer index by name.
///
/// Returns the layer index (0..31) if found, or -1 if no layer with that
/// name exists.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` bytes.
///
/// A negative `name_len`, or a null `name_ptr` with a nonzero `name_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_layer_get_by_name(domain: u8, name_ptr: *const u8, name_len: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => {
                report("name_ptr", err);
                return -1;
            }
        };
        with_layer_names(domain, |names| names.index_of(name).map(i32::from).unwrap_or(-1)).unwrap_or_else(|| {
            set_last_error("no world pointer set");
            -2
        })
    })
}

/// Get the name of a layer by index.
///
/// Returns the number of UTF-8 bytes written on success. Returns 0 if the
/// layer has no name, the index is out of range or `buf_len` is negative. If
/// `out_buf` is null or too small, returns the negated required byte length
/// and writes nothing.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes, or be null.
///
/// A negative `buf_len` is refused with the last error set; a null `out_buf` is
/// a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_layer_get_name(domain: u8, layer: i32, out_buf: *mut u8, buf_len: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to
        // query the length.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        if !(0..32).contains(&layer) {
            return 0;
        }
        with_layer_names(domain, |names| {
            let Some(name) = names.get(layer as u8) else {
                return 0;
            };
            let len = name.len() as i32;
            if copy_exact(out, name.as_bytes()).is_complete() {
                len
            } else {
                -len
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            i32::MIN
        })
    })
}

#[cfg(test)]
#[path = "../tests/ffi/layer/mod.rs"]
mod tests;

/// Resolve a named collision preset into its concrete collider filter.
/// # Safety
/// `ptr` must point to `len` bytes.
///
/// A negative `len`, or a null `ptr` with a nonzero `len`, is refused with the
/// last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collision_preset_get(
    ptr: *const u8,
    len: i32,
    membership: Out<'_, u32>,
    mask: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `ptr` as `len` readable bytes.
        let name = match unsafe { utf8(ptr, len) } {
            Ok(name) => name,
            Err(err) => return report("ptr", err),
        };
        if membership.is_null() {
            return report("membership", ArgError::Null { len: None });
        }
        if mask.is_null() {
            return report("mask", ArgError::Null { len: None });
        }
        acacia_scripting_core::ffi::access::read_world(|world| {
            let settings = world.get_resource::<acacia_app::CollisionSettings>();
            let Some(filter) = settings.as_ref().and_then(|settings| settings.presets.get(name)) else {
                set_last_error("unknown collision preset");
                return StatusCode::InvalidArgument;
            };
            membership.write(filter.membership);
            mask.write(filter.mask);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

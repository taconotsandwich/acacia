use super::*;

/// Reads nested bus inheritance (0/1), or 255 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_inherit_bus(id: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read(|events| events.inherit_bus(AudioEventId(id)).map(u8::from)).unwrap_or(super::super::FFI_ERROR_BOOL)
    })
}

/// Selects parent bus inheritance before starting or after stopping a nested
/// instrument.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_inherit_bus(id: u32, enabled: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if enabled > 1 {
            return value::invalid("bus inheritance must be zero or one");
        }
        mutate(|events| events.set_inherit_bus(AudioEventId(id), enabled != 0))
    })
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_get_bus(id: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        read(|events| {
            let bus = instance(events, id)?.bus();
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(bus, out))
        })
        .unwrap_or(-1)
    })
}

/// Reads nested parameter inheritance (0/1), or 255 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_inherit_parameters(id: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read(|events| events.inherit_parameters(AudioEventId(id)).map(u8::from)).unwrap_or(super::super::FFI_ERROR_BOOL)
    })
}

/// Enables or disables nested parameter inheritance on the next event update.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_inherit_parameters(id: u32, enabled: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if enabled > 1 {
            return value::invalid("parameter inheritance must be zero or one");
        }
        mutate(|events| events.set_inherit_parameters(AudioEventId(id), enabled != 0))
    })
}

/// Writes the event's nested child id to `out`, or 0 when it has none.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_child(id: u32, out: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            read(|events| Ok(events.child(AudioEventId(id))?.map_or(0, |child| child.0))),
        )
    })
}

/// Writes the id of the event that owns this nested event to `out`, or 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_parent(id: u32, out: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            read(|events| Ok(instance(events, id)?.parent().map_or(0, |parent| parent.0))),
        )
    })
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_get_asset_reference(id: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        read(|events| {
            let reference = instance(events, id)?.asset_reference();
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(reference, out))
        })
        .unwrap_or(-1)
    })
}

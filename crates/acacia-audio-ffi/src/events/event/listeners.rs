use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

use super::{instance, mutate, read, value};
use acacia_audio_core::AudioEventId;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_listeners(id: u32, present: u8, mask: u8, blend: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if present > 1 {
            return value::invalid("listener selection presence must be zero or one");
        }
        mutate(|events| {
            let selection = (present != 0)
                .then(|| crate::device::listeners::selection(mask, blend))
                .transpose()?;
            events.set_listeners(AudioEventId::from_raw(id), selection)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_listeners(
    id: u32,
    present: Out<'_, u8>,
    mask: Out<'_, u8>,
    blend: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if present.is_null() {
            return report("present", ArgError::Null { len: None });
        }
        if mask.is_null() {
            return report("mask", ArgError::Null { len: None });
        }
        if blend.is_null() {
            return report("blend", ArgError::Null { len: None });
        }
        match read(|events| Ok(instance(events, id)?.listeners())) {
            Ok(selection) => {
                present.write(u8::from(selection.is_some()));
                mask.write(selection.map_or(0, |selection| selection.mask));
                blend.write(selection.map_or(0, |selection| selection.blend as u8));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effective_listeners(
    id: u32,
    mask: Out<'_, u8>,
    blend: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if mask.is_null() {
            return report("mask", ArgError::Null { len: None });
        }
        if blend.is_null() {
            return report("blend", ArgError::Null { len: None });
        }
        match read(|events| Ok(instance(events, id)?.effective_listeners())) {
            Ok(selection) => {
                mask.write(selection.mask);
                blend.write(selection.blend as u8);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

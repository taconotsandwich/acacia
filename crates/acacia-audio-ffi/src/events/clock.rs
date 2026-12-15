use acacia_scripting_core::{StatusCode, abi::Out};

/// Original clock notices omitted by bounded catch-up, before queue fan-out.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_dropped_notices(out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::value::write(out, super::event::read(|events| Ok(events.dropped_clock_notices())))
    })
}

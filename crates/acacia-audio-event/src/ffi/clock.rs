use acacia_scripting_core::{StatusCode, abi::Out};

/// Original clock notices omitted by bounded catch-up, before queue fan-out.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_dropped_notices(out: Out<'_, u64>) -> StatusCode {
    super::value::write(
        out,
        super::event::read(|events| Ok(events.dropped_clock_notices())),
    )
}

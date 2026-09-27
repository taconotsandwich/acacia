use super::*;

/// Writes the event's nested child id to `out`, or 0 when it has none.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_child(id: u32, out: Out<'_, u32>) -> StatusCode {
    value::write(
        out,
        read(|events| Ok(events.child(AudioEventId(id))?.map_or(0, |child| child.0))),
    )
}

/// Writes the id of the event that owns this nested event to `out`, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_parent(id: u32, out: Out<'_, u32>) -> StatusCode {
    value::write(
        out,
        read(|events| Ok(instance(events, id)?.parent().map_or(0, |parent| parent.0))),
    )
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_get_asset_reference(
    id: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    read(|events| {
        let reference = instance(events, id)?.asset_reference();
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        Ok(value::copy_text(reference, out))
    })
    .unwrap_or(-1)
}

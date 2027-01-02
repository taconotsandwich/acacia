use super::event;
use crate::value;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi as abi;

#[cfg(test)]
#[path = "../tests/events/ffi_device_changes.rs"]
mod device_change_tests;

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_get_marker_name(id: u32, marker: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        event::read(|events| {
            let marker = events
                .marker(AudioEventId::from_raw(id), marker)
                .ok_or_else(|| AudioError::InvalidEvent("unknown marker".into()))?;
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(&marker.name, out))
        })
        .unwrap_or(-1)
    })
}

#[cfg(test)]
pub(crate) fn drain_audio_engine_events() -> (Vec<acacia_events::FfiEngineEvent>, Vec<u8>) {
    use acacia_events::{DRAIN_FLAG_ADVANCE_CURSOR, EventBlock, FfiEngineEvent, FfiEngineEventBatchInfo};
    use acacia_ffi_abi::Out;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::ffi::events::acacia_events_drain;

    let mut events = vec![FfiEngineEvent::default(); 64];
    let mut arena = vec![0u8; 4096];
    let mut all_events = Vec::new();
    let mut all_arena = Vec::new();
    loop {
        let mut info = FfiEngineEventBatchInfo::default();
        // SAFETY: `events` and `arena` point to initialized writable buffers matching their lengths.
        let status = unsafe {
            acacia_events_drain(
                EventBlock::AUDIO_MASK,
                0,
                0,
                DRAIN_FLAG_ADVANCE_CURSOR,
                events.as_mut_ptr(),
                events.len() as i32,
                arena.as_mut_ptr(),
                arena.len() as i32,
                Out::from(&mut info),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        let count = info.read_count as usize;
        if count == 0 && (info.status_flags & acacia_events::BATCH_STATUS_INSUFFICIENT_BUFFER) != 0 {
            let new_events = (events.len() * 2).max(info.total_available as usize);
            let new_arena = (arena.len() * 2).max(info.arena_written as usize);
            events.resize(new_events, FfiEngineEvent::default());
            arena.resize(new_arena, 0);
            continue;
        }
        let base_offset = all_arena.len() as u32;
        all_arena.extend_from_slice(&arena[..info.arena_written as usize]);
        for mut evt in events[..count].iter().copied() {
            if evt.payload_len > 0 {
                evt.payload_offset += base_offset;
            }
            all_events.push(evt);
        }
        if count as u32 >= info.total_available {
            break;
        }
    }
    (all_events, all_arena)
}

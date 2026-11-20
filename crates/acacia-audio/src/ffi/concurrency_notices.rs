use super::{status, value};
use crate::event::concurrency::SharedConcurrency;
use crate::{AudioNotice, AudioState, ConcurrencyDecision, ConcurrencyPlayback};
use acacia_scripting_core::abi::{self, Out};
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{
    FfiAudioConcurrencyDecision, FfiAudioConcurrencyDiagnostics, FfiAudioNotice, StatusCode,
};
use std::mem::MaybeUninit;

pub(super) fn begin_poll() -> Option<SharedConcurrency> {
    read_resource_optional::<AudioState, _>(|audio| {
        audio.concurrency.lock().polled_decisions.clear();
        audio.concurrency.clone()
    })
    .flatten()
}

pub(super) fn retain(
    shared: &SharedConcurrency,
    decision: ConcurrencyDecision,
    storage: Option<crate::memory::MemoryReservation>,
) -> u32 {
    let mut concurrency = shared.lock();
    let index = concurrency.polled_decisions.len() as u32;
    concurrency
        .polled_decisions
        .push_reserved((decision, storage));
    index
}

/// Fills `out` from slot `count` on with decisions published outside the
/// event queue, and returns the new count.
pub(super) fn append(out: &mut [MaybeUninit<FfiAudioNotice>], count: usize) -> usize {
    read_resource_optional::<AudioState, _>(|audio| {
        let mut concurrency = audio.concurrency.lock();
        let mut count = count;
        while count < out.len() {
            let Some(crate::event::notices::StoredNotice {
                notice: AudioNotice::ConcurrencyDecision(decision),
                _storage: storage,
            }) = concurrency.decisions.poll_managed_entry()
            else {
                break;
            };
            out[count].write(FfiAudioNotice {
                kind: 12,
                index: concurrency.polled_decisions.len() as u32,
                dsp_sample: decision.dsp_sample,
                sample_rate: decision.sample_rate,
                input_session: 0,
                instance: 0,
                bar: 0,
                beat: 0.0,
                position: 0.0,
            });
            concurrency
                .polled_decisions
                .push_reserved((decision, storage));
            count += 1;
        }
        count
    })
    .flatten()
    .unwrap_or(count)
}

fn decision<T>(index: u32, read: impl FnOnce(&ConcurrencyDecision) -> T) -> Result<T, StatusCode> {
    status::read(|audio| {
        audio
            .concurrency
            .lock()
            .polled_decisions
            .get(index as usize)
            .map(|(decision, _)| read(decision))
    })?
    .ok_or_else(|| value::invalid("concurrency decision is outside the last notice batch"))
}

fn playback(value: ConcurrencyPlayback) -> (u8, u32) {
    match value {
        ConcurrencyPlayback::Event(id) => (0, id.0),
        ConcurrencyPlayback::Voice(id) => (1, id.0),
    }
}

/// Writes decision `index` of the last notice batch to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_concurrency_decision_get(
    index: u32,
    out: Out<'_, FfiAudioConcurrencyDecision>,
) -> StatusCode {
    let result = decision(index, |decision| {
        let (playback_kind, playback_id) = playback(decision.playback);
        let (replacement_kind, replacement_id) =
            decision.replacement.map(playback).unwrap_or((255, 0));
        FfiAudioConcurrencyDecision {
            owner: decision.owner,
            dsp_sample: decision.dsp_sample,
            sample_rate: decision.sample_rate,
            playback: playback_id,
            replacement: replacement_id,
            playback_kind,
            replacement_kind,
            kind: decision.kind as u8,
            scope: decision.scope as u8,
            reason: decision.reason as u8,
            rule: decision.rule.map_or(255, |rule| rule as u8),
        }
    });
    value::write(out, result)
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_concurrency_decision_get_name(
    index: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    decision(index, |decision| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        value::copy_text(&decision.name, out)
    })
    .unwrap_or(-1)
}

/// Writes the concurrency rejection, stealing and dropped-notice counters to
/// `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_concurrency_get_diagnostics(
    out: Out<'_, FfiAudioConcurrencyDiagnostics>,
) -> StatusCode {
    let result = status::read(|audio| {
        let diagnostics = audio.concurrency_diagnostics();
        FfiAudioConcurrencyDiagnostics {
            rejected: diagnostics.rejected,
            stolen: diagnostics.stolen,
            dropped_notices: diagnostics.dropped_notices,
        }
    });
    value::write(out, result)
}

#[cfg(test)]
#[path = "../tests/ffi_concurrency_notices.rs"]
mod tests;

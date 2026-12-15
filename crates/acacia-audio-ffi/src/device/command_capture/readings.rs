use crate::ffi_types::{
    FfiAudioConstantQSnapshot, FfiAudioEnvelopeSnapshot, FfiAudioLoudnessSnapshot, FfiAudioOnsetEvent,
    FfiAudioOnsetSnapshot, FfiAudioSpectrumSnapshot,
};
use acacia_scripting_core::abi::{self, Out};

use super::super::{analysis::ffi_loudness, analysis_read as read};
use super::{replay::with_replay, value};

/// Returns 1 when published, 0 when absent, or -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_get_loudness(
    id: u64,
    analyzer: u64,
    out: Out<'_, FfiAudioLoudnessSnapshot>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        value::write_optional(
            out,
            with_replay(id, |replay| Ok(replay.loudness(analyzer).map(ffi_loudness))),
        )
    })
}

/// Returns 1 when published, 0 when absent, or -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_get_envelope(
    id: u64,
    analyzer: u64,
    out: Out<'_, FfiAudioEnvelopeSnapshot>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        value::write_optional(
            out,
            with_replay(id, |replay| Ok(replay.envelope(analyzer).map(read::envelope))),
        )
    })
}

/// Returns 1 when published, 0 when absent, or -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_get_onset(
    id: u64,
    analyzer: u64,
    out: Out<'_, FfiAudioOnsetSnapshot>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let Ok(out) = value::output(out) else {
            return -1;
        };
        #[cfg(feature = "analysis")]
        {
            value::write_optional(
                out,
                with_replay(id, |replay| Ok(replay.onset(analyzer).map(read::onset))),
            )
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = (id, analyzer, out);
            read::disabled()
        }
    })
}

/// Returns 1 when published, 0 when absent, or -1 on failure. A null `out`
/// is rejected without consuming.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_poll_onset(
    id: u64,
    analyzer: u64,
    out: Out<'_, FfiAudioOnsetEvent>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let Ok(out) = value::output(out) else {
            return -1;
        };
        #[cfg(feature = "analysis")]
        {
            value::write_optional(
                out,
                with_replay(id, |replay| Ok(replay.poll_onset(analyzer).map(read::onset_event))),
            )
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = (id, analyzer, out);
            read::disabled()
        }
    })
}

/// Required count, zero if absent, or -1 on failure. Short buffers write nothing.
///
/// # Safety
/// `counts` must be null or point to at least `capacity` writable `u64`
/// values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_command_replay_read_loudness_histogram(
    id: u64,
    analyzer: u64,
    out: Out<'_, FfiAudioLoudnessSnapshot>,
    counts: *mut u64,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `counts` as null or writable for `capacity`
        // values, as this export's contract states.
        let counts = unsafe { abi::out_slice(counts, capacity) };
        read::histogram(out, counts, |histogram| {
            with_replay(id, |replay| Ok(replay.read_loudness_histogram(analyzer, histogram)))
        })
    })
}

/// Required bin count, zero if absent, or -1 on failure. Short buffers write nothing.
///
/// # Safety
/// `magnitudes` must be null or point to at least `capacity` writable floats,
/// and `phases` must be null or point to at least `capacity` writable floats
/// apart from `magnitudes`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_command_replay_read_spectrum(
    id: u64,
    analyzer: u64,
    out: Out<'_, FfiAudioSpectrumSnapshot>,
    magnitudes: *mut f32,
    phases: *mut f32,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `magnitudes` as null or writable for
        // `capacity` floats, as this export's contract states.
        let magnitudes = unsafe { abi::out_slice(magnitudes, capacity) };
        // SAFETY: the caller passes `phases` as null, which skips phase output, or
        // writable for `capacity` floats apart from `magnitudes`, as this export's
        // contract states.
        let phases = unsafe { abi::query_out_slice(phases, capacity) };
        let Some(outputs) = read::spectral_outputs(out, magnitudes, phases) else {
            return -1;
        };
        #[cfg(feature = "analysis")]
        {
            read::spectrum(outputs, |snapshot| {
                with_replay(id, |replay| Ok(replay.read_spectrum(analyzer, snapshot)))
            })
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = (id, analyzer, outputs);
            read::disabled()
        }
    })
}

/// Required band count, zero if absent, or -1 on failure. Short buffers write nothing.
///
/// # Safety
/// `magnitudes` must be null or point to at least `capacity` writable floats,
/// and `phases` must be null or point to at least `capacity` writable floats
/// apart from `magnitudes`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_command_replay_read_constant_q(
    id: u64,
    analyzer: u64,
    out: Out<'_, FfiAudioConstantQSnapshot>,
    magnitudes: *mut f32,
    phases: *mut f32,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `magnitudes` as null or writable for
        // `capacity` floats, as this export's contract states.
        let magnitudes = unsafe { abi::out_slice(magnitudes, capacity) };
        // SAFETY: the caller passes `phases` as null, which skips phase output, or
        // writable for `capacity` floats apart from `magnitudes`, as this export's
        // contract states.
        let phases = unsafe { abi::query_out_slice(phases, capacity) };
        let Some(outputs) = read::spectral_outputs(out, magnitudes, phases) else {
            return -1;
        };
        #[cfg(feature = "analysis")]
        {
            read::constant_q(outputs, |snapshot| {
                with_replay(id, |replay| Ok(replay.read_constant_q(analyzer, snapshot)))
            })
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = (id, analyzer, outputs);
            read::disabled()
        }
    })
}

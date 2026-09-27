use std::cell::RefCell;

use acacia_scripting_core::abi::{self, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{
    FfiAudioConstantQSnapshot, FfiAudioEnvelopeSnapshot, FfiAudioLoudnessSnapshot,
    FfiAudioOnsetEvent, FfiAudioOnsetSnapshot, FfiAudioSpectrumSnapshot,
};

use super::{value, with_job};
use crate::LoudnessHistogram;
#[cfg(feature = "analysis")]
use crate::{ConstantQSnapshot, SpectrumSnapshot};

thread_local! {
    static LOUDNESS: RefCell<LoudnessHistogram> = RefCell::new(LoudnessHistogram::default());
    #[cfg(feature = "analysis")]
    static SPECTRUM: RefCell<SpectrumSnapshot> = RefCell::new(SpectrumSnapshot::default());
    #[cfg(feature = "analysis")]
    static CONSTANT_Q: RefCell<ConstantQSnapshot> = RefCell::new(ConstantQSnapshot::default());
}

#[cfg(not(feature = "analysis"))]
fn disabled() -> i32 {
    value::invalid("spectral and onset analysis require the audio_analysis build feature");
    -1
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_analysis_get_loudness(
    id: u64,
    out: Out<'_, FfiAudioLoudnessSnapshot>,
) -> i32 {
    value::write_optional(
        out,
        with_job(id, |job| {
            Ok(job.loudness().map(super::super::analysis::ffi_loudness))
        }),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_analysis_get_envelope(
    id: u64,
    out: Out<'_, FfiAudioEnvelopeSnapshot>,
) -> i32 {
    value::write_optional(
        out,
        with_job(id, |job| {
            Ok(job.envelope().map(|snapshot| FfiAudioEnvelopeSnapshot {
                level: snapshot.level,
                sample_rate: snapshot.sample_rate,
                dsp_sample: snapshot.dsp_sample,
                sequence: snapshot.sequence,
            }))
        }),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_analysis_get_onset(
    id: u64,
    out: Out<'_, FfiAudioOnsetSnapshot>,
) -> i32 {
    let Ok(out) = value::output(out) else {
        return -1;
    };
    #[cfg(feature = "analysis")]
    {
        value::write_optional(
            out,
            with_job(id, |job| {
                Ok(job.onset().map(|snapshot| FfiAudioOnsetSnapshot {
                    flux: snapshot.flux,
                    threshold: snapshot.threshold,
                    rms: snapshot.rms,
                    sample_rate: snapshot.sample_rate,
                    dsp_sample: snapshot.dsp_sample,
                    sequence: snapshot.sequence,
                    onset_count: snapshot.onset_count,
                    last_onset_sample: snapshot.last_onset_sample,
                    dropped_events: snapshot.dropped_events,
                }))
            }),
        )
    }
    #[cfg(not(feature = "analysis"))]
    {
        let _ = (id, out);
        disabled()
    }
}

/// A null `out` is rejected without consuming.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_analysis_poll_onset(
    id: u64,
    out: Out<'_, FfiAudioOnsetEvent>,
) -> i32 {
    let Ok(out) = value::output(out) else {
        return -1;
    };
    #[cfg(feature = "analysis")]
    {
        value::write_optional(
            out,
            with_job(id, |job| {
                Ok(job.poll_onset().map(|event| FfiAudioOnsetEvent {
                    dsp_sample: event.dsp_sample,
                    strength: event.strength,
                    sample_rate: event.sample_rate,
                }))
            }),
        )
    }
    #[cfg(not(feature = "analysis"))]
    {
        let _ = (id, out);
        disabled()
    }
}

/// Required count, zero if no publication, or -1 on failure. Short buffers write nothing.
///
/// # Safety
/// `counts` must be null or point to at least `capacity` writable `u64`
/// values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_analysis_read_loudness_histogram(
    id: u64,
    out: Out<'_, FfiAudioLoudnessSnapshot>,
    counts: *mut u64,
    capacity: i32,
) -> i32 {
    let Ok(out) = value::output(out) else {
        return -1;
    };
    // SAFETY: the caller passes `counts` as null or writable for `capacity`
    // values, as this export's contract states.
    let counts = match unsafe { abi::out_slice(counts, capacity) } {
        Ok(counts) => counts,
        Err(err) => {
            report("counts", err);
            return -1;
        }
    };
    LOUDNESS.with_borrow_mut(|histogram| {
        with_job(id, |job| {
            if !job.read_loudness_histogram(histogram) {
                return Ok(0);
            }
            let copied = abi::copy_exact(counts, &histogram.counts);
            if copied.is_complete() {
                out.write(super::super::analysis::ffi_loudness(histogram.snapshot));
            }
            Ok(copied.required as i32)
        })
        .unwrap_or(-1)
    })
}

/// Required bin count, zero if no publication, or -1 on failure. Short buffers write nothing.
///
/// # Safety
/// `magnitudes` must be null or point to at least `capacity` writable floats,
/// and `phases` must be null or point to at least `capacity` writable floats
/// apart from `magnitudes`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_analysis_read_spectrum(
    id: u64,
    out: Out<'_, FfiAudioSpectrumSnapshot>,
    magnitudes: *mut f32,
    phases: *mut f32,
    capacity: i32,
) -> i32 {
    let Ok(out) = value::output(out) else {
        return -1;
    };
    // SAFETY: the caller passes `magnitudes` as null or writable for
    // `capacity` floats, as this export's contract states.
    let magnitudes = match unsafe { abi::out_slice(magnitudes, capacity) } {
        Ok(magnitudes) => magnitudes,
        Err(err) => {
            report("magnitudes", err);
            return -1;
        }
    };
    // SAFETY: the caller passes `phases` as null, which skips phase output, or
    // writable for `capacity` floats apart from `magnitudes`, as this export's
    // contract states.
    let phases = match unsafe { abi::query_out_slice(phases, capacity) } {
        Ok(phases) => phases,
        Err(err) => {
            report("phases", err);
            return -1;
        }
    };
    #[cfg(feature = "analysis")]
    {
        SPECTRUM.with_borrow_mut(|snapshot| {
            with_job(id, |job| {
                if !job.read_spectrum(snapshot) {
                    return Ok(0);
                }
                let copied = abi::copy_exact(magnitudes, &snapshot.magnitudes);
                if copied.is_complete() {
                    // Phases share `capacity`, so they fit once the
                    // magnitudes do; a null `phases` borrows as empty.
                    if !phases.is_empty() {
                        let _ = abi::copy_exact(phases, &snapshot.phases);
                    }
                    out.write(FfiAudioSpectrumSnapshot {
                        sample_rate: snapshot.sample_rate,
                        window_size: snapshot.window_size as u32,
                        dsp_sample: snapshot.dsp_sample,
                        sequence: snapshot.sequence,
                        rms: snapshot.rms,
                        first_bin: snapshot.first_bin as u32,
                        centroid_hz: snapshot.centroid_hz(),
                    });
                }
                Ok(copied.required as i32)
            })
            .unwrap_or(-1)
        })
    }
    #[cfg(not(feature = "analysis"))]
    {
        let _ = (id, out, magnitudes, phases);
        disabled()
    }
}

/// Required band count, zero if no publication, or -1 on failure. Short buffers write nothing.
///
/// # Safety
/// `magnitudes` must be null or point to at least `capacity` writable floats,
/// and `phases` must be null or point to at least `capacity` writable floats
/// apart from `magnitudes`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_analysis_read_constant_q(
    id: u64,
    out: Out<'_, FfiAudioConstantQSnapshot>,
    magnitudes: *mut f32,
    phases: *mut f32,
    capacity: i32,
) -> i32 {
    let Ok(out) = value::output(out) else {
        return -1;
    };
    // SAFETY: the caller passes `magnitudes` as null or writable for
    // `capacity` floats, as this export's contract states.
    let magnitudes = match unsafe { abi::out_slice(magnitudes, capacity) } {
        Ok(magnitudes) => magnitudes,
        Err(err) => {
            report("magnitudes", err);
            return -1;
        }
    };
    // SAFETY: the caller passes `phases` as null, which skips phase output, or
    // writable for `capacity` floats apart from `magnitudes`, as this export's
    // contract states.
    let phases = match unsafe { abi::query_out_slice(phases, capacity) } {
        Ok(phases) => phases,
        Err(err) => {
            report("phases", err);
            return -1;
        }
    };
    #[cfg(feature = "analysis")]
    {
        CONSTANT_Q.with_borrow_mut(|snapshot| {
            with_job(id, |job| {
                if !job.read_constant_q(snapshot) {
                    return Ok(0);
                }
                let copied = abi::copy_exact(magnitudes, &snapshot.magnitudes);
                if copied.is_complete() {
                    if !phases.is_empty() {
                        let _ = abi::copy_exact(phases, &snapshot.phases);
                    }
                    out.write(FfiAudioConstantQSnapshot {
                        min_hz: snapshot.min_hz,
                        bands_per_octave: snapshot.bands_per_octave as u32,
                        sample_rate: snapshot.sample_rate,
                        window_size: snapshot.window_size as u32,
                        dsp_sample: snapshot.dsp_sample,
                        sequence: snapshot.sequence,
                    });
                }
                Ok(copied.required as i32)
            })
            .unwrap_or(-1)
        })
    }
    #[cfg(not(feature = "analysis"))]
    {
        let _ = (id, out, magnitudes, phases);
        disabled()
    }
}

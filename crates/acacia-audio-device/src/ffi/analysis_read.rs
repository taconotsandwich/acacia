//! Result marshalling shared by offline clip analysis and command replay.

use core::mem::MaybeUninit;
use std::cell::RefCell;

use acacia_scripting_core::abi::{self, ArgError, Out};
use acacia_scripting_core::error_buffer::report;
#[cfg(feature = "analysis")]
use acacia_scripting_core::{
    FfiAudioConstantQSnapshot, FfiAudioOnsetEvent, FfiAudioOnsetSnapshot, FfiAudioSpectrumSnapshot,
};
use acacia_scripting_core::{FfiAudioEnvelopeSnapshot, FfiAudioLoudnessSnapshot, StatusCode};

use super::analysis::ffi_loudness;
use acacia_audio_core::ffi::value;
use acacia_audio_mixer::analysis::LoudnessHistogram;
#[cfg(feature = "analysis")]
use acacia_audio_mixer::{analysis::ConstantQSnapshot, analysis::SpectrumSnapshot};

thread_local! {
    static LOUDNESS: RefCell<LoudnessHistogram> = RefCell::new(LoudnessHistogram::default());
    #[cfg(feature = "analysis")]
    static SPECTRUM: RefCell<SpectrumSnapshot> = RefCell::new(SpectrumSnapshot::default());
    #[cfg(feature = "analysis")]
    static CONSTANT_Q: RefCell<ConstantQSnapshot> = RefCell::new(ConstantQSnapshot::default());
}

type Buffer<'a, T> = &'a mut [MaybeUninit<T>];
/// A spectral read's checked `out`, `magnitudes` and `phases`.
pub(super) type SpectralOutputs<'a, T> = (Out<'a, T>, Buffer<'a, f32>, Buffer<'a, f32>);

#[cfg(not(feature = "analysis"))]
pub(super) fn disabled() -> i32 {
    value::invalid("spectral and onset analysis require the audio_analysis build feature");
    -1
}

pub(super) fn envelope(
    snapshot: acacia_audio_mixer::analysis::EnvelopeSnapshot,
) -> FfiAudioEnvelopeSnapshot {
    FfiAudioEnvelopeSnapshot {
        level: snapshot.level,
        sample_rate: snapshot.sample_rate,
        dsp_sample: snapshot.dsp_sample,
        sequence: snapshot.sequence,
    }
}

#[cfg(feature = "analysis")]
pub(super) fn onset(
    snapshot: acacia_audio_mixer::analysis::OnsetSnapshot,
) -> FfiAudioOnsetSnapshot {
    FfiAudioOnsetSnapshot {
        flux: snapshot.flux,
        threshold: snapshot.threshold,
        rms: snapshot.rms,
        sample_rate: snapshot.sample_rate,
        dsp_sample: snapshot.dsp_sample,
        sequence: snapshot.sequence,
        onset_count: snapshot.onset_count,
        last_onset_sample: snapshot.last_onset_sample,
        dropped_events: snapshot.dropped_events,
    }
}

#[cfg(feature = "analysis")]
pub(super) fn onset_event(event: acacia_audio_mixer::analysis::OnsetEvent) -> FfiAudioOnsetEvent {
    FfiAudioOnsetEvent {
        dsp_sample: event.dsp_sample,
        strength: event.strength,
        sample_rate: event.sample_rate,
    }
}

/// The output arguments of a spectral read, refused in argument order: a
/// null `out`, then unusable `magnitudes`, then unusable `phases`. A null
/// `phases` borrows as empty and skips phase output.
pub(super) fn spectral_outputs<'a, T>(
    out: Out<'a, T>,
    magnitudes: Result<Buffer<'a, f32>, ArgError>,
    phases: Result<Buffer<'a, f32>, ArgError>,
) -> Option<SpectralOutputs<'a, T>> {
    let out = value::output(out).ok()?;
    let magnitudes = magnitudes.map_err(|err| report("magnitudes", err)).ok()?;
    let phases = phases.map_err(|err| report("phases", err)).ok()?;
    Some((out, magnitudes, phases))
}

/// Copies the histogram `read` publishes into `counts` and its snapshot to
/// `out`. Returns the required count, zero if nothing is published, or -1 on
/// failure. Short buffers write nothing.
pub(super) fn histogram(
    out: Out<'_, FfiAudioLoudnessSnapshot>,
    counts: Result<Buffer<'_, u64>, ArgError>,
    read: impl FnOnce(&mut LoudnessHistogram) -> Result<bool, StatusCode>,
) -> i32 {
    let Ok(out) = value::output(out) else {
        return -1;
    };
    let counts = match counts {
        Ok(counts) => counts,
        Err(err) => {
            report("counts", err);
            return -1;
        }
    };
    LOUDNESS.with_borrow_mut(|histogram| {
        read(histogram)
            .map(|published| {
                if !published {
                    return 0;
                }
                let copied = abi::copy_exact(counts, &histogram.counts);
                if copied.is_complete() {
                    out.write(ffi_loudness(histogram.snapshot));
                }
                copied.required as i32
            })
            .unwrap_or(-1)
    })
}

/// Copies `magnitudes` and, when the caller asked for them, `phases`. Phases
/// share the capacity, so they fit once the magnitudes do.
#[cfg(feature = "analysis")]
fn copy_bins(
    out: (Buffer<'_, f32>, Buffer<'_, f32>),
    magnitudes: &[f32],
    phases: &[f32],
) -> abi::Copied {
    let copied = abi::copy_exact(out.0, magnitudes);
    if copied.is_complete() && !out.1.is_empty() {
        let _ = abi::copy_exact(out.1, phases);
    }
    copied
}

/// Copies the spectrum `read` publishes. Returns the required bin count, zero
/// if nothing is published, or -1 on failure. Short buffers write nothing.
#[cfg(feature = "analysis")]
pub(super) fn spectrum(
    (out, magnitudes, phases): SpectralOutputs<'_, FfiAudioSpectrumSnapshot>,
    read: impl FnOnce(&mut SpectrumSnapshot) -> Result<bool, StatusCode>,
) -> i32 {
    SPECTRUM.with_borrow_mut(|snapshot| {
        read(snapshot)
            .map(|published| {
                if !published {
                    return 0;
                }
                let copied =
                    copy_bins((magnitudes, phases), &snapshot.magnitudes, &snapshot.phases);
                if copied.is_complete() {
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
                copied.required as i32
            })
            .unwrap_or(-1)
    })
}

/// Copies the constant-Q bands `read` publishes. Returns the required band
/// count, zero if nothing is published, or -1 on failure. Short buffers write
/// nothing.
#[cfg(feature = "analysis")]
pub(super) fn constant_q(
    (out, magnitudes, phases): SpectralOutputs<'_, FfiAudioConstantQSnapshot>,
    read: impl FnOnce(&mut ConstantQSnapshot) -> Result<bool, StatusCode>,
) -> i32 {
    CONSTANT_Q.with_borrow_mut(|snapshot| {
        read(snapshot)
            .map(|published| {
                if !published {
                    return 0;
                }
                let copied =
                    copy_bins((magnitudes, phases), &snapshot.magnitudes, &snapshot.phases);
                if copied.is_complete() {
                    out.write(FfiAudioConstantQSnapshot {
                        min_hz: snapshot.min_hz,
                        bands_per_octave: snapshot.bands_per_octave as u32,
                        sample_rate: snapshot.sample_rate,
                        window_size: snapshot.window_size as u32,
                        dsp_sample: snapshot.dsp_sample,
                        sequence: snapshot.sequence,
                    });
                }
                copied.required as i32
            })
            .unwrap_or(-1)
    })
}

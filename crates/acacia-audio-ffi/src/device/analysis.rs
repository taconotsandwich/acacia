//! The analysis exports: the managed twin of the bus spectrum and loudness
//! taps on `AudioMixer`.

use acacia_audio_core::engine::RawId as _;
use std::cell::RefCell;

use crate::ffi_types::{FfiAudioLoudnessSnapshot, FfiAudioSpectrumSnapshot};
use acacia_ffi_abi::{self as abi, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

use super::{FFI_ERROR_BOOL, mixer};
use crate::value;
use acacia_audio_analysis::{AudioLoudnessHistogram, AudioLoudnessSnapshot};
#[cfg(feature = "analysis")]
use acacia_audio_analysis::{AudioSpectrumOptions, AudioSpectrumSnapshot, AudioSpectrumWindow};
use acacia_audio_core::AudioBusId;

thread_local! {
    /// The histogram a read lands in before it is copied out.
    static LOUDNESS_SCRATCH: RefCell<AudioLoudnessHistogram> = RefCell::new(AudioLoudnessHistogram::default());
}

#[cfg(feature = "analysis")]
thread_local! {
    /// The analysis a read lands in before it is copied out, kept so that
    /// polling every frame does not allocate.
    static SCRATCH: RefCell<AudioSpectrumSnapshot> = RefCell::new(AudioSpectrumSnapshot::default());
}

#[cfg(feature = "analysis")]
pub(super) fn window(value: u8) -> Result<AudioSpectrumWindow, StatusCode> {
    match value {
        0 => Ok(AudioSpectrumWindow::Hann),
        1 => Ok(AudioSpectrumWindow::Rectangular),
        2 => Ok(AudioSpectrumWindow::Hamming),
        3 => Ok(AudioSpectrumWindow::Blackman),
        4 => Ok(AudioSpectrumWindow::Triangle),
        5 => Ok(AudioSpectrumWindow::BlackmanHarris),
        _ => Err(value::invalid("audio spectrum window must be in 0..=5")),
    }
}

#[cfg(not(feature = "analysis"))]
fn disabled() -> StatusCode {
    value::invalid("spectrum analysis requires the audio_analysis build feature")
}

/// Start a spectrum tap on the bus, replacing one already running there.
/// `window` is Hann 0, Rectangular 1, Hamming 2, Blackman 3, Triangle 4 or
/// BlackmanHarris 5. A `hop_size` of 0 takes half the window; `max_hz` -1
/// selects Nyquist. The selected range must contain an FFT bin center.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_start_spectrum(
    bus: u32,
    window_size: u32,
    window: u8,
    hop_size: u32,
    min_hz: f32,
    max_hz: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "analysis")]
        {
            let window = match self::window(window) {
                Ok(window) => window,
                Err(error) => return error,
            };
            let options = {
                let mut options = AudioSpectrumOptions::default()
                    .with_window_size(window_size as usize)
                    .with_window(window)
                    .with_hop_size(hop_size as usize)
                    .with_min_hz(min_hz);
                options.max_hz = (max_hz != -1.0).then_some(max_hz);
                options
            };
            mixer::mutate(|mixer| mixer.start_spectrum(AudioBusId::from_raw(bus), &options))
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = (bus, window_size, window, hop_size, min_hz, max_hz);
            disabled()
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_stop_spectrum(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "analysis")]
        {
            mixer::mutate(|mixer| mixer.stop_spectrum(AudioBusId::from_raw(bus)))
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = bus;
            disabled()
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_is_spectrum_running(bus: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "analysis")]
        {
            mixer::read(|mixer| Ok(u8::from(mixer.spectrum_running(AudioBusId::from_raw(bus)))))
                .unwrap_or(FFI_ERROR_BOOL)
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = bus;
            disabled();
            FFI_ERROR_BOOL
        }
    })
}

/// Write the newest analysis of the bus to `out` and its bins to
/// `magnitudes`, and return the bin count; with a `capacity` short of that
/// count nothing is written. 0 when there is no analysis: no tap runs, none
/// has completed a hop yet, or the render thread kept overtaking the read.
/// -1 on failure.
///
/// # Safety
/// `magnitudes` must be null or point to at least `capacity` writable `f32`
/// values. `phases` may be null to skip phase output, otherwise writable for
/// `capacity` floats and disjoint from all other output buffers.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_read_spectrum(
    bus: u32,
    out: Out<'_, FfiAudioSpectrumSnapshot>,
    magnitudes: *mut f32,
    phases: *mut f32,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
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
            SCRATCH.with_borrow_mut(|snapshot| {
                match mixer::read(|mixer| Ok(mixer.read_spectrum(AudioBusId::from_raw(bus), snapshot))) {
                    Err(_) => -1,
                    Ok(false) => 0,
                    Ok(true) => {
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
                        copied.required as i32
                    }
                }
            })
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = (bus, out, magnitudes, phases);
            disabled();
            -1
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_start_loudness(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| mixer::mutate(|mixer| mixer.start_loudness(AudioBusId::from_raw(bus))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_stop_loudness(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| mixer::mutate(|mixer| mixer.stop_loudness(AudioBusId::from_raw(bus))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_is_loudness_running(bus: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        mixer::read(|mixer| Ok(u8::from(mixer.loudness_running(AudioBusId::from_raw(bus))))).unwrap_or(FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_reset_loudness(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mixer::read(|mixer| mixer.reset_loudness(AudioBusId::from_raw(bus)))
            .err()
            .unwrap_or(StatusCode::Ok)
    })
}

/// Returns 1 with the newest reading of the bus written to `out`, 0 while
/// no tap runs or none has completed a block, and -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_loudness(bus: u32, out: Out<'_, FfiAudioLoudnessSnapshot>) -> i32 {
    acacia_ffi_abi::guard(|| {
        let reading = mixer::read(|mixer| Ok(mixer.loudness(AudioBusId::from_raw(bus)).map(ffi_loudness)));
        value::write_optional(out, reading)
    })
}

/// Read short-term histogram counts and the corresponding loudness snapshot.
/// Returns required bins (1000), zero before publication, or -1 on error.
/// Capacity smaller than the bin count writes nothing. Bins start at -70 LUFS
/// with width 0.1 LU; the last also contains all higher values.
///
/// # Safety
/// `counts` must be null or point to at least `capacity` writable `u64`
/// values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_read_loudness_histogram(
    bus: u32,
    out: Out<'_, FfiAudioLoudnessSnapshot>,
    counts: *mut u64,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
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
        LOUDNESS_SCRATCH.with_borrow_mut(|histogram| {
            match mixer::read(|mixer| Ok(mixer.read_loudness_histogram(AudioBusId::from_raw(bus), histogram))) {
                Err(_) => -1,
                Ok(false) => 0,
                Ok(true) => {
                    let copied = abi::copy_exact(counts, &histogram.counts);
                    if copied.is_complete() {
                        out.write(ffi_loudness(histogram.snapshot));
                    }
                    copied.required as i32
                }
            }
        })
    })
}

pub fn ffi_loudness(reading: AudioLoudnessSnapshot) -> FfiAudioLoudnessSnapshot {
    FfiAudioLoudnessSnapshot {
        momentary_lufs: reading.momentary_lufs,
        short_term_lufs: reading.short_term_lufs,
        integrated_lufs: reading.integrated_lufs,
        max_momentary_lufs: reading.max_momentary_lufs,
        max_short_term_lufs: reading.max_short_term_lufs,
        true_peak_dbtp: reading.true_peak_dbtp,
        loudness_range_lu: reading.loudness_range_lu,
        percentile_10_lufs: reading.percentile_10_lufs,
        percentile_95_lufs: reading.percentile_95_lufs,
        sample_rate: reading.sample_rate,
        dsp_sample: reading.dsp_sample,
        sequence: reading.sequence,
    }
}

#[cfg(test)]
#[path = "../tests/device/ffi_analysis.rs"]
pub(crate) mod tests;

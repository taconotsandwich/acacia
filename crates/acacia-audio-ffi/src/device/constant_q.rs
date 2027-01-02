#[cfg(feature = "analysis")]
use acacia_audio_core::engine::RawId as _;
#[cfg(feature = "analysis")]
use std::cell::RefCell;

use crate::ffi_types::FfiAudioConstantQSnapshot;
use acacia_ffi_abi::{self as abi, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

use super::FFI_ERROR_BOOL;
#[cfg(feature = "analysis")]
use super::mixer;
use crate::value;
#[cfg(feature = "analysis")]
use acacia_audio_analysis::AudioConstantQSnapshot;

#[cfg(feature = "analysis")]
thread_local! {
    static SCRATCH: RefCell<AudioConstantQSnapshot> = RefCell::new(AudioConstantQSnapshot::default());
}

#[cfg(not(feature = "analysis"))]
fn disabled() -> StatusCode {
    value::invalid("constant-Q analysis requires the audio_analysis build feature")
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_start_constant_q(
    bus: u32,
    min_hz: f32,
    bands: u32,
    bands_per_octave: u32,
    hop_size: u32,
    window: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "analysis")]
        {
            let window = match super::analysis::window(window) {
                Ok(window) => window,
                Err(error) => return error,
            };
            let options = acacia_audio_analysis::AudioConstantQOptions::default()
                .with_min_hz(min_hz)
                .with_bands(bands as usize)
                .with_bands_per_octave(bands_per_octave as usize)
                .with_hop_size(hop_size as usize)
                .with_window(window);
            mixer::mutate(|mixer| mixer.start_constant_q(acacia_audio_core::AudioBusId::from_raw(bus), &options))
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = (bus, min_hz, bands, bands_per_octave, hop_size, window);
            disabled()
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_stop_constant_q(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "analysis")]
        {
            mixer::mutate(|mixer| mixer.stop_constant_q(acacia_audio_core::AudioBusId::from_raw(bus)))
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
pub extern "C" fn acacia_audio_mixer_is_constant_q_running(bus: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "analysis")]
        {
            mixer::read(|mixer| {
                Ok(u8::from(
                    mixer.constant_q_running(acacia_audio_core::AudioBusId::from_raw(bus)),
                ))
            })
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

/// Returns the required band count, zero before a publication, or -1 on error.
/// A short capacity writes nothing. Null phases skips phase output.
///
/// # Safety
/// `magnitudes` must be null or writable for `capacity` floats. `phases` may
/// be null to skip phase output, otherwise writable for `capacity` floats and
/// disjoint from `magnitudes`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_read_constant_q(
    bus: u32,
    out: Out<'_, FfiAudioConstantQSnapshot>,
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
                match mixer::read(|mixer| {
                    Ok(mixer.read_constant_q(acacia_audio_core::AudioBusId::from_raw(bus), snapshot))
                }) {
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

#[cfg(test)]
#[path = "../tests/device/ffi_constant_q.rs"]
pub(crate) mod tests;

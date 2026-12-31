use std::sync::Arc;

use acacia_core::AssetId;
use acacia_ffi_abi::{self as abi, ArgError, IdOut, Out};
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::{alloc_asset_handle, loaded_asset};
use acacia_scripting_core::error_buffer::{report, set_last_error};

use crate::value;
use acacia_audio_core::{AudioClip, AudioWaveform};

/// Copies complete interleaved PCM frames into a loaded clip. The returned
/// asset handle owns the clip until released with `acacia_asset_handle_release`.
///
/// # Safety
///
/// `samples` points to `len` readable floats, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_clip_buffered(
    samples: *const f32,
    len: u32,
    sample_rate: u32,
    channels: u16,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        if sample_rate == 0
            || channels == 0
            || usize::from(channels) > acacia_audio_core::MAX_AUDIO_CHANNELS
            || !len.is_multiple_of(u32::from(channels))
        {
            return value::invalid("buffered audio requires a positive sample rate, 1..=64 channels, and whole frames");
        }
        // SAFETY: the caller passes `samples` as `len` readable floats, or a zero
        // length.
        let samples = match unsafe { abi::slice(samples, len) } {
            Ok(samples) => samples,
            Err(err) => return report("samples", err),
        };
        let frames = u64::from(len) / u64::from(channels);
        let clip = AudioClip::buffered(
            Arc::from(samples),
            sample_rate,
            channels,
            frames,
            frames as f64 / f64::from(sample_rate),
        );
        publish_audio_clip(clip, out_id, out_handle)
    })
}

/// The returned asset handle owns the clip until released with `acacia_asset_handle_release`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_generated(
    waveform: u8,
    hz: f64,
    seconds: f64,
    sample_rate: u32,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let waveform = match resolve_waveform(waveform) {
            Ok(waveform) => waveform,
            Err(error) => return error,
        };
        if !hz.is_finite() || hz < 0.0 || !seconds.is_finite() || seconds < 0.0 {
            return value::invalid("generated audio frequency and duration must be finite and nonnegative");
        }
        if sample_rate == 0 || sample_rate > i32::MAX as u32 {
            return value::invalid("generated audio sample rate must fit a positive signed integer");
        }
        let frames = (seconds * f64::from(sample_rate)).round();
        let max_frames = isize::MAX as usize / size_of::<f32>();
        if !frames.is_finite() || frames >= max_frames as f64 || !(hz * frames).is_finite() {
            return value::invalid("generated audio clip exceeds the sample buffer limits");
        }
        let clip = AudioClip::generated(waveform, hz, seconds, sample_rate);
        publish_audio_clip(clip, out_id, out_handle)
    })
}

pub(super) fn resolve_waveform(waveform: u8) -> Result<AudioWaveform, StatusCode> {
    Ok(match waveform {
        0 => AudioWaveform::Sine,
        1 => AudioWaveform::Square,
        2 => AudioWaveform::Sawtooth,
        3 => AudioWaveform::Triangle,
        4 => AudioWaveform::Noise,
        _ => return Err(value::invalid("generated audio waveform is invalid")),
    })
}

/// Publishes `clip` as an owned asset into outputs the exported caller has
/// already checked.
pub(super) fn publish_audio_clip(clip: AudioClip, out_id: IdOut<'_>, out_handle: Out<'_, u64>) -> StatusCode {
    let id = AssetId::new();
    let handle = Handle::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    if !acacia_loader::engine::handle_set_loaded(&handle, clip) {
        set_last_error("audio clip could not be published");
        return StatusCode::InternalError;
    }
    out_id.write(*id.value().as_bytes());
    out_handle.write(alloc_asset_handle(UntypedHandle::from_typed(&handle)));
    StatusCode::Ok
}

pub fn resolve_audio_clip_handle(handle: u64) -> Result<Arc<AudioClip>, StatusCode> {
    if handle == 0 {
        set_last_error("audio asset handle is empty");
        return Err(StatusCode::InvalidArgument);
    }
    let Some(clip) = loaded_asset::<AudioClip>(handle) else {
        set_last_error("audio asset handle is not a loaded AudioClipAsset");
        return Err(StatusCode::InvalidArgument);
    };
    resolve_audio_clip_asset(clip)
}

pub fn resolve_audio_clip_asset(clip: Arc<AudioClip>) -> Result<Arc<AudioClip>, StatusCode> {
    if !acacia_audio_core::engine::load_type_matches_data(&clip) {
        set_last_error("audio clip load type does not match clip data");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(clip)
}

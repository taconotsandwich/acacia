use std::sync::Arc;

use acacia_core::AssetId;
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{ArgError, IdOut, Out};
use acacia_scripting_core::assets::{alloc_asset_handle, loaded_asset};
use acacia_scripting_core::error_buffer::{report, set_last_error};

use super::value;
use crate::{AudioClip, Waveform};

/// The returned asset handle owns the clip until released with `acacia_handle_release`.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_generated(
    waveform: u8,
    hz: f64,
    seconds: f64,
    sample_rate: u32,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
) -> StatusCode {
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
        return value::invalid(
            "generated audio frequency and duration must be finite and nonnegative",
        );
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
}

pub(super) fn resolve_waveform(waveform: u8) -> Result<Waveform, StatusCode> {
    Ok(match waveform {
        0 => Waveform::Sine,
        1 => Waveform::Square,
        2 => Waveform::Sawtooth,
        3 => Waveform::Triangle,
        4 => Waveform::Noise,
        _ => return Err(value::invalid("generated audio waveform is invalid")),
    })
}

/// Publishes `clip` as an owned asset into outputs the exported caller has
/// already checked.
pub(super) fn publish_audio_clip(
    clip: AudioClip,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    let id = AssetId::new();
    let handle = Handle::new(id);
    handle.set_loading();
    if !handle.set_loaded(clip) {
        set_last_error("audio clip could not be published");
        return StatusCode::InternalError;
    }
    out_id.write(*id.uuid().as_bytes());
    out_handle.write(alloc_asset_handle(UntypedHandle::from_typed(&handle)));
    StatusCode::Ok
}

pub(crate) fn resolve_audio_clip_handle(handle: u64) -> Result<Arc<AudioClip>, StatusCode> {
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

pub(crate) fn resolve_audio_clip_asset(clip: Arc<AudioClip>) -> Result<Arc<AudioClip>, StatusCode> {
    if !clip.load_type_matches_data() {
        set_last_error("audio clip load type does not match clip data");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(clip)
}

pub mod options;

pub mod readings;
pub use readings::{
    acacia_audio_analysis_get_envelope, acacia_audio_analysis_get_loudness, acacia_audio_analysis_get_onset,
    acacia_audio_analysis_poll_onset, acacia_audio_analysis_read_constant_q,
    acacia_audio_analysis_read_loudness_histogram, acacia_audio_analysis_read_spectrum,
};

use std::sync::{Arc, Mutex, PoisonError};

use crate::ffi_types::{FfiAudioClipAnalysisOptions, FfiAudioClipAnalysisProgress};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::SyncHandleTable;
use acacia_scripting_core::abi::{self, In, Out};
use acacia_scripting_core::error_buffer::report;

use super::status_from_audio_error;
use crate::value;
use acacia_audio_analysis::{AudioClipAnalysis, AudioClipAnalysisProgress};

type Job = Arc<Mutex<AudioClipAnalysis>>;
static JOBS: SyncHandleTable<Job> = SyncHandleTable::new();

fn with_job<T>(
    id: u64,
    operation: impl FnOnce(&mut AudioClipAnalysis) -> Result<T, acacia_audio_core::AudioError>,
) -> Result<T, StatusCode> {
    let job = JOBS
        .get_cloned(id)
        .ok_or_else(|| value::invalid("unknown or released clip analysis"))?;
    let mut job = job.lock().unwrap_or_else(PoisonError::into_inner);
    operation(&mut job).map_err(status_from_audio_error)
}

fn progress(value: AudioClipAnalysisProgress) -> FfiAudioClipAnalysisProgress {
    FfiAudioClipAnalysisProgress {
        start_frame: value.start_frame,
        processed_frames: value.processed_frames,
        total_frames: value.total_frames.unwrap_or(0),
        sample_rate: value.sample_rate,
        channels: value.channels,
        state: value.state as u8,
        total_known: u8::from(value.total_frames.is_some()),
        peak: value.peak,
        rms: value.rms,
    }
}

/// Create an independent offline job. It keeps its own PCM/decoder ownership;
/// releasing the source asset does not invalidate it. Release with analysis_release.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_analysis_create(
    memory: u64,
    clip: u64,
    options: In<'_, FfiAudioClipAnalysisOptions>,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let options = match abi::required(options) {
            Ok(options) => options,
            Err(err) => return report("options", err),
        };
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let memory = match super::memory::resolve(memory) {
            Ok(memory) => memory,
            Err(error) => return error,
        };
        let options = match options::decode(options) {
            Ok(options) => options,
            Err(error) => return error,
        };
        let clip = match super::clip::resolve_audio_clip_handle(clip) {
            Ok(clip) => clip,
            Err(error) => return error,
        };
        let analysis = match AudioClipAnalysis::new(&clip, &options, &memory) {
            Ok(analysis) => analysis,
            Err(error) => return status_from_audio_error(error),
        };
        let Some(id) = JOBS.insert(Arc::new(Mutex::new(analysis))) else {
            return value::invalid("clip analysis handle space exhausted");
        };
        out.write(id);
        StatusCode::Ok
    })
}

/// Null `out` is rejected before processing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_analysis_step(
    id: u64,
    max_frames: u32,
    out: Out<'_, FfiAudioClipAnalysisProgress>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        value::write(out, with_job(id, |job| job.step(max_frames as usize).map(progress)))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_analysis_get_progress(
    id: u64,
    out: Out<'_, FfiAudioClipAnalysisProgress>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| value::write(out, with_job(id, |job| Ok(progress(job.progress())))))
}

/// Returns UTF-8 byte count; short buffers are not written. Negative means error.
///
/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_analysis_get_error(id: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        with_job(id, |job| Ok(value::copy_text(job.error().unwrap_or(""), out))).unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_analysis_release(id: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if JOBS.remove(id).is_some() {
            StatusCode::Ok
        } else {
            value::invalid("unknown or released clip analysis")
        }
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_offline.rs"]
pub(crate) mod tests;

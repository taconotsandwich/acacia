use super::*;
use acacia_audio_core::AudioClip;
use acacia_audio_mixer::analysis::AudioClipAnalysisState;
use acacia_scripting_core::assets::release_asset_handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::{FfiAudioEnvelopeSnapshot, FfiAudioLoudnessSnapshot};

fn asset(samples: Vec<f32>) -> u64 {
    let frames = samples.len() as u64;
    let clip = AudioClip::buffered(samples.into(), 48000, 1, frames, frames as f64 / 48000.0);
    let mut id = [0; 16];
    let mut handle = 0;
    assert_eq!(
        crate::ffi::clip::publish_audio_clip(clip, Out::from(&mut id), Out::from(&mut handle)),
        StatusCode::Ok
    );
    handle
}

/// Loudness and a peak envelope; disabled tap fields are ignored.
fn options() -> FfiAudioClipAnalysisOptions {
    FfiAudioClipAnalysisOptions {
        flags: 1 | 2,
        envelope_attack_ms: 0.0,
        envelope_release_ms: 0.0,
        envelope_hop_size: 256,
        envelope_mode: 0,
        spectrum_window_size: 0,
        spectrum_hop_size: 0,
        spectrum_window: 0,
        spectrum_min_hz: 0.0,
        spectrum_max_hz: 0.0,
        constant_q_min_hz: 0.0,
        constant_q_bands: 0,
        constant_q_bands_per_octave: 0,
        constant_q_hop_size: 0,
        constant_q_window: 0,
        onset_window_size: 0,
        onset_hop_size: 0,
        onset_sensitivity: 0.0,
        onset_history_ms: 0.0,
        onset_min_interval_ms: 0.0,
        onset_silence_db: 0.0,
        onset_event_capacity: 0,
        start_frame: 0,
        end_frame: 0,
    }
}

const NO_PROGRESS: FfiAudioClipAnalysisProgress = FfiAudioClipAnalysisProgress {
    processed_frames: 7,
    total_frames: 7,
    sample_rate: 7,
    channels: 7,
    state: 7,
    total_known: 7,
    peak: -1.0,
    rms: -1.0,
    start_frame: 7,
};

fn create(
    memory: u64,
    clip: u64,
    options: &FfiAudioClipAnalysisOptions,
    id: &mut u64,
) -> StatusCode {
    acacia_audio_analysis_create(memory, clip, Some(options), Out::from(id))
}

/// Read the job's loudness histogram into `header` and `counts`.
fn read_histogram(
    id: u64,
    header: &mut FfiAudioLoudnessSnapshot,
    counts: &mut [u64],
    capacity: i32,
) -> i32 {
    assert!(capacity <= counts.len() as i32);
    // SAFETY: `counts` is writable for at least `capacity` values.
    unsafe {
        acacia_audio_analysis_read_loudness_histogram(
            id,
            Out::from(header),
            counts.as_mut_ptr(),
            capacity,
        )
    }
}

#[test]
fn selected_range_uses_full_width_source_frames_and_preserves_output_on_rejection() {
    let memory = MemoryHandle::new();
    let clip = asset(vec![1.0, 0.25, -0.5, 0.75, 1.0]);
    let mut config = options();
    config.flags |= 32;
    config.start_frame = 1;
    config.end_frame = u64::from(u32::MAX) + 4;
    let mut id = 777;
    assert_eq!(
        create(memory.0, clip, &config, &mut id),
        StatusCode::InvalidArgument
    );
    assert_eq!(id, 777);
    config.end_frame = 4;
    assert_eq!(create(memory.0, clip, &config, &mut id), StatusCode::Ok);
    release_asset_handle(clip).unwrap();
    let mut result = NO_PROGRESS;
    assert_eq!(
        acacia_audio_analysis_step(id, 512, Out::from(&mut result)),
        StatusCode::Ok
    );
    assert_eq!(result.start_frame, 1);
    assert_eq!(result.processed_frames, 3);
    assert_eq!(result.total_frames, 3);
    assert_eq!(result.peak, 0.75);
    let mut envelope = FfiAudioEnvelopeSnapshot {
        level: -1.0,
        sample_rate: 7,
        dsp_sample: 7,
        sequence: 7,
    };
    assert_eq!(
        acacia_audio_analysis_get_envelope(id, Out::from(&mut envelope)),
        1
    );
    assert_eq!(envelope.dsp_sample, 4);
    assert_eq!(acacia_audio_analysis_release(id), StatusCode::Ok);
}

#[test]
fn jobs_own_sources_and_can_step_on_a_worker_without_a_world() {
    let memory = MemoryHandle::new();
    let clip = asset(vec![0.0, 0.5, -1.0, 0.5]);
    let mut id = 0;
    assert_eq!(create(memory.0, clip, &options(), &mut id), StatusCode::Ok);
    release_asset_handle(clip).unwrap();
    assert_eq!(
        acacia_audio_analysis_step(id, 4, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out: null pointer");
    let progress = std::thread::spawn(move || {
        let mut out = NO_PROGRESS;
        assert_eq!(
            acacia_audio_analysis_get_progress(id, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out.processed_frames, 0);
        assert_eq!(
            acacia_audio_analysis_step(id, 4, Out::from(&mut out)),
            StatusCode::Ok
        );
        out
    })
    .join()
    .unwrap();
    assert_eq!(progress.processed_frames, 4);
    assert_eq!(progress.total_frames, 4);
    assert_eq!(progress.total_known, 1);
    assert_eq!(progress.state, AudioClipAnalysisState::Finished as u8);
    assert_eq!(progress.peak, 1.0);
    assert_eq!(progress.rms, (1.5_f32 / 4.0).sqrt());
    let mut reading = FfiAudioEnvelopeSnapshot {
        level: -1.0,
        sample_rate: 7,
        dsp_sample: 7,
        sequence: 7,
    };
    assert_eq!(
        acacia_audio_analysis_get_envelope(id, Out::from(&mut reading)),
        1
    );
    assert_eq!(reading.level, 0.5);
    let mut loudness = crate::ffi::analysis::ffi_loudness(
        acacia_audio_mixer::analysis::LoudnessSnapshot::default(),
    );
    let mut counts = [u64::MAX; 1002];
    assert_eq!(read_histogram(id, &mut loudness, &mut counts, 999), 1000);
    assert_eq!(counts, [u64::MAX; 1002]);
    assert_eq!(read_histogram(id, &mut loudness, &mut counts, 1002), 1000);
    assert_eq!(loudness.dsp_sample, 4);
    assert_eq!(counts[..1000], [0; 1000]);
    assert_eq!(counts[1000..], [u64::MAX; 2]);
    assert_eq!(acacia_audio_analysis_release(id), StatusCode::Ok);
    assert_eq!(
        acacia_audio_analysis_release(id),
        StatusCode::InvalidArgument
    );
    assert!(with_job(id, |job| Ok(job.progress())).is_err());
}

#[test]
fn failed_jobs_retain_their_error_and_bad_create_does_not_publish_a_handle() {
    let memory = MemoryHandle::new();
    let clip = asset(vec![f32::NAN]);
    let mut id = 0;
    let mut invalid = options();
    invalid.flags = 64;
    assert_eq!(
        create(memory.0, clip, &invalid, &mut id),
        StatusCode::InvalidArgument
    );
    assert_eq!(id, 0);
    assert_eq!(
        acacia_audio_analysis_create(memory.0, clip, None, Out::from(&mut id)),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "options: null pointer");
    assert_eq!(id, 0);
    assert_eq!(create(memory.0, clip, &options(), &mut id), StatusCode::Ok);
    let mut progress = NO_PROGRESS;
    assert_ne!(
        acacia_audio_analysis_step(id, 1, Out::from(&mut progress)),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_analysis_get_progress(id, Out::from(&mut progress)),
        StatusCode::Ok
    );
    assert_eq!(progress.state, AudioClipAnalysisState::Failed as u8);
    // SAFETY: a null buffer with a zero capacity asks for the length.
    let length = unsafe { acacia_audio_analysis_get_error(id, std::ptr::null_mut(), 0) };
    assert!(length > 0);
    let mut bytes = vec![0; length as usize];
    // SAFETY: `bytes` is writable for `length` bytes.
    let written = unsafe { acacia_audio_analysis_get_error(id, bytes.as_mut_ptr(), length) };
    assert_eq!(written, length);
    assert!(std::str::from_utf8(&bytes).unwrap().contains("non-finite"));
    release_asset_handle(clip).unwrap();
    assert_eq!(acacia_audio_analysis_release(id), StatusCode::Ok);
}

#[cfg(feature = "analysis")]
#[test]
fn spectral_results_and_onset_events_cross_the_offline_abi() {
    use acacia_scripting_core::{
        FfiAudioConstantQSnapshot, FfiAudioOnsetEvent, FfiAudioSpectrumSnapshot,
    };

    let memory = MemoryHandle::new();
    let clip = asset(
        (0..1500)
            .map(|i| (std::f32::consts::TAU * 1500.0 * i as f32 / 48000.0).sin())
            .collect(),
    );
    let mut config = options();
    config.flags |= 4 | 8 | 16;
    config.spectrum_window_size = 256;
    config.spectrum_hop_size = 256;
    config.spectrum_window = 1;
    config.spectrum_min_hz = 1125.0;
    config.spectrum_max_hz = 1875.0;
    config.constant_q_min_hz = 1500.0;
    config.constant_q_bands = 1;
    config.constant_q_bands_per_octave = 12;
    config.constant_q_hop_size = 256;
    config.constant_q_window = 1;
    config.onset_window_size = 1024;
    config.onset_hop_size = 256;
    config.onset_sensitivity = 1.5;
    config.onset_history_ms = 200.0;
    config.onset_min_interval_ms = 50.0;
    config.onset_silence_db = -60.0;
    config.onset_event_capacity = 4;
    let mut id = 0;
    assert_eq!(create(memory.0, clip, &config, &mut id), StatusCode::Ok);
    let mut progress = NO_PROGRESS;
    assert_eq!(
        acacia_audio_analysis_step(id, 2000, Out::from(&mut progress)),
        StatusCode::Ok
    );
    let mut spectrum = FfiAudioSpectrumSnapshot {
        sample_rate: 7,
        window_size: 7,
        dsp_sample: 7,
        sequence: 7,
        rms: -1.0,
        first_bin: 7,
        centroid_hz: -1.0,
    };
    let mut constant_q = FfiAudioConstantQSnapshot {
        min_hz: -1.0,
        bands_per_octave: 7,
        sample_rate: 7,
        window_size: 7,
        dsp_sample: 7,
        sequence: 7,
    };
    let mut magnitudes = [-1.0; 5];
    let mut phases = [-9.0; 5];
    let read_spectrum = |spectrum: &mut FfiAudioSpectrumSnapshot,
                         magnitudes: &mut [f32; 5],
                         phases: &mut [f32; 5],
                         capacity: i32| {
        // SAFETY: both buffers are writable for 5 floats, at least
        // `capacity`, and do not overlap.
        unsafe {
            acacia_audio_analysis_read_spectrum(
                id,
                Out::from(spectrum),
                magnitudes.as_mut_ptr(),
                phases.as_mut_ptr(),
                capacity,
            )
        }
    };
    assert_eq!(
        read_spectrum(&mut spectrum, &mut magnitudes, &mut phases, 4),
        5
    );
    assert_eq!(magnitudes, [-1.0; 5]);
    assert_eq!(phases, [-9.0; 5]);
    assert_eq!(
        read_spectrum(&mut spectrum, &mut magnitudes, &mut phases, 5),
        5
    );
    assert_eq!(spectrum.first_bin, 6);
    assert!((magnitudes[2] - 1.0).abs() < 0.001);
    // SAFETY: both buffers are writable for 5 floats and do not overlap.
    let bands = unsafe {
        acacia_audio_analysis_read_constant_q(
            id,
            Out::from(&mut constant_q),
            magnitudes.as_mut_ptr(),
            phases.as_mut_ptr(),
            5,
        )
    };
    assert_eq!(bands, 1);
    assert_eq!(constant_q.dsp_sample, 1500);
    assert!((magnitudes[0] - 1.0).abs() < 0.01);
    assert_eq!(acacia_audio_analysis_poll_onset(id, Out::null()), -1);
    assert_eq!(peek_last_error(), "out: null pointer");
    let mut event = FfiAudioOnsetEvent {
        dsp_sample: 7,
        strength: -1.0,
        sample_rate: 7,
    };
    assert_eq!(
        acacia_audio_analysis_poll_onset(id, Out::from(&mut event)),
        1
    );
    assert!(event.strength > 0.0);
    release_asset_handle(clip).unwrap();
    assert_eq!(acacia_audio_analysis_release(id), StatusCode::Ok);
}

/// An independent budget, released on drop.
struct MemoryHandle(u64);

impl MemoryHandle {
    fn new() -> Self {
        let mut handle = 0;
        assert_eq!(
            crate::ffi::acacia_audio_memory_create(Out::from(&mut handle)),
            StatusCode::Ok
        );
        Self(handle)
    }
}

impl Drop for MemoryHandle {
    fn drop(&mut self) {
        assert_eq!(
            crate::ffi::acacia_audio_memory_release(self.0),
            StatusCode::Ok
        );
    }
}

#[test]
fn offline_budget_failure_does_not_publish_a_job_and_releasing_the_budget_keeps_the_job_valid() {
    let memory = MemoryHandle::new();
    let clip = asset(vec![0.25; 128]);
    let mut id = 777;
    assert_eq!(
        crate::ffi::acacia_audio_set_memory_limit(memory.0, 2, 0),
        StatusCode::Ok
    );
    assert_eq!(
        create(memory.0, clip, &options(), &mut id),
        StatusCode::PoolFull
    );
    assert_eq!(id, 777);
    assert_eq!(
        crate::ffi::acacia_audio_set_memory_limit(memory.0, 2, u64::MAX),
        StatusCode::Ok
    );
    assert_eq!(create(memory.0, clip, &options(), &mut id), StatusCode::Ok);
    drop(memory);
    release_asset_handle(clip).unwrap();
    std::thread::spawn(move || {
        let mut progress = NO_PROGRESS;
        assert_eq!(
            acacia_audio_analysis_step(id, 128, Out::from(&mut progress)),
            StatusCode::Ok
        );
        assert_eq!(progress.processed_frames, 128);
        assert_eq!(acacia_audio_analysis_release(id), StatusCode::Ok);
    })
    .join()
    .unwrap();
}

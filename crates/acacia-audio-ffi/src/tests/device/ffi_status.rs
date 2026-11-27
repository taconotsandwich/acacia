use crate::device::{
    FFI_ERROR_BOOL, acacia_audio_get_diagnostics, acacia_audio_get_web_autoplay_resumed,
};
use crate::ffi_types::FfiAudioDiagnostics;
use acacia_audio_clock::DspClock;
use acacia_audio_device::AudioState;
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_io::runtime_control::AudioRuntimeControl;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use acacia_audio_voice::stream::diagnostics::AudioDiagnosticsInternal;
use acacia_ecs::world::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

const SENTINEL: FfiAudioDiagnostics = FfiAudioDiagnostics {
    voices_rejected: 17,
    scheduled_rejected: 17,
    commands_dropped: 17,
    callback_deadline_misses: 17,
    render_avg_micros: 17,
    render_max_micros: 17,
    output_starvations: 17,
    output_underrun_frames: 17,
    stream_starvations: 17,
    stream_underrun_frames: 17,
    reclaim_overflow: 17,
    render_avg_percent: 17.0,
    render_max_percent: 17.0,
    stream_avg_micros: 17,
    stream_max_micros: 17,
    stream_processing_avg_micros: 17,
    stream_processing_max_micros: 17,
    stream_io_avg_micros: 17,
    stream_io_max_micros: 17,
    stream_io_calls: 17,
    stream_io_bytes: 17,
    render_window: 17,
    render_measurements: 17,
    stream_window: 17,
    stream_measurements: 17,
};

#[test]
fn status_reads_live_activation_and_all_diagnostics_without_truncating_counts() {
    let config = AudioConfig::default();
    let (sender, _receiver) = acacia_audio_clock::transport::runtime_channel(1);
    let (_reclaim_sender, reclaims) =
        reclaim_channel(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let control = AudioRuntimeControl::new(Default::default());
    let diagnostics = AudioDiagnostics::default();
    let state = AudioState::from_runtime(
        sender,
        Arc::new(DspClock::new(config.sample_rate)),
        diagnostics.clone(),
        reclaims,
        control.clone(),
        control.begin_generation(),
        true,
        &config,
    )
    .unwrap();
    let mut world = World::new();
    world.insert_resource(state);
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_get_web_autoplay_resumed(), 0);
        control.autoplay_resumed.store(true, Ordering::Release);
        assert_eq!(acacia_audio_get_web_autoplay_resumed(), 1);
        control.autoplay_resumed.store(false, Ordering::Release);
        assert_eq!(acacia_audio_get_web_autoplay_resumed(), 0);

        diagnostics.reject_voice();
        diagnostics.reject_scheduled();
        diagnostics.drop_command();
        diagnostics.record_callback_deadline_miss();
        diagnostics.record_render_cost(0, Duration::from_micros(40), 480, 48_000);
        diagnostics.record_stream_cost(
            0,
            Duration::from_micros(120),
            acacia_audio_codec::stream::io::IoCost {
                elapsed: Duration::from_micros(80),
                calls: 3,
                bytes: u64::from(u32::MAX) + 9,
                max_read_bytes: 0,
            },
        );
        let underrun = u64::from(u32::MAX) + 37;
        diagnostics.record_output_underrun(underrun + 5);
        diagnostics.record_stream_underrun(underrun);
        diagnostics.record_reclaim_overflow();
        let mut out = SENTINEL;
        assert_eq!(
            acacia_audio_get_diagnostics(Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out.voices_rejected, 1);
        assert_eq!(out.scheduled_rejected, 1);
        assert_eq!(out.commands_dropped, 1);
        assert_eq!(out.callback_deadline_misses, 1);
        assert_eq!(out.render_avg_micros, 40);
        assert_eq!(out.render_max_micros, 40);
        assert_eq!(out.output_starvations, 1);
        assert_eq!(out.output_underrun_frames, underrun + 5);
        assert_eq!(out.stream_starvations, 1);
        assert_eq!(out.stream_underrun_frames, underrun);
        assert_eq!(out.reclaim_overflow, 1);
        assert_eq!(out.render_avg_percent, 0.4);
        assert_eq!(out.render_max_percent, 0.4);
        assert_eq!(out.stream_avg_micros, 120);
        assert_eq!(out.stream_max_micros, 120);
        assert_eq!(out.stream_processing_avg_micros, 40);
        assert_eq!(out.stream_processing_max_micros, 40);
        assert_eq!(out.stream_io_avg_micros, 80);
        assert_eq!(out.stream_io_max_micros, 80);
        assert_eq!(out.stream_io_calls, 3);
        assert_eq!(out.stream_io_bytes, u64::from(u32::MAX) + 9);
        assert_eq!((out.render_window, out.stream_window), (0, 0));
        assert_eq!((out.render_measurements, out.stream_measurements), (1, 1));
    })
    .expect("no world is bound");
}

#[test]
fn unavailable_status_and_invalid_storage_report_failure_without_writing() {
    assert_eq!(acacia_audio_get_web_autoplay_resumed(), FFI_ERROR_BOOL);
    assert_eq!(
        acacia_audio_get_diagnostics(Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out: null pointer");
    let mut storage = SENTINEL;
    assert_eq!(
        acacia_audio_get_diagnostics(Out::from(&mut storage)),
        StatusCode::InternalError
    );
    assert_eq!(storage, SENTINEL);
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_get_web_autoplay_resumed(), FFI_ERROR_BOOL);
    })
    .expect("no world is bound");
}

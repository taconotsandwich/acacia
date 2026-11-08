use crate::ffi::{
    FFI_ERROR_BOOL, acacia_audio_get_diagnostics, acacia_audio_get_web_autoplay_resumed,
};
use crate::mixer::diagnostics::AudioDiagnostics;
use crate::mixer::reclaim::reclaim_channel;
use crate::state::AudioRuntimeControl;
use crate::{AudioConfig, AudioState, DspClock};
use acacia_ecs::world::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiAudioDiagnostics, StatusCode};
use std::mem::MaybeUninit;
use std::sync::Arc;
use std::sync::atomic::Ordering;

#[test]
fn status_reads_live_activation_and_all_diagnostics_without_truncating_counts() {
    let config = AudioConfig::default();
    let (sender, _receiver) = crate::transport::runtime_channel(1);
    let (_reclaim_sender, reclaims) = reclaim_channel(1);
    let control = AudioRuntimeControl::new();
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
    );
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
        let underrun = u64::from(u32::MAX) + 37;
        diagnostics.record_output_underrun(underrun + 5);
        diagnostics.record_stream_underrun(underrun);
        diagnostics.record_reclaim_overflow();
        let mut out = MaybeUninit::<FfiAudioDiagnostics>::uninit();
        assert_eq!(acacia_audio_get_diagnostics(Some(&mut out)), StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the diagnostics.
        let out = unsafe { out.assume_init() };
        assert_eq!(out.voices_rejected, 1);
        assert_eq!(out.scheduled_rejected, 1);
        assert_eq!(out.commands_dropped, 1);
        assert_eq!(out.callback_deadline_misses, 1);
        assert_eq!(out.output_starvations, 1);
        assert_eq!(out.output_underrun_frames, underrun + 5);
        assert_eq!(out.stream_starvations, 1);
        assert_eq!(out.stream_underrun_frames, underrun);
        assert_eq!(out.reclaim_overflow, 1);
    })
    .expect("no world is bound");
}

#[test]
fn unavailable_status_and_invalid_storage_report_failure_without_writing() {
    assert_eq!(acacia_audio_get_web_autoplay_resumed(), FFI_ERROR_BOOL);
    assert_eq!(
        acacia_audio_get_diagnostics(None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out: null pointer");
    let sentinel = FfiAudioDiagnostics {
        voices_rejected: 17,
        scheduled_rejected: 17,
        commands_dropped: 17,
        callback_deadline_misses: 17,
        output_starvations: 17,
        output_underrun_frames: 17,
        stream_starvations: 17,
        stream_underrun_frames: 17,
        reclaim_overflow: 17,
    };
    let mut storage = MaybeUninit::new(sentinel);
    assert_eq!(
        acacia_audio_get_diagnostics(Some(&mut storage)),
        StatusCode::InternalError
    );
    // SAFETY: `MaybeUninit::new` initialized the storage, and the export only
    // ever writes whole diagnostics to it.
    assert_eq!(unsafe { storage.assume_init() }, sentinel);
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_get_web_autoplay_resumed(), FFI_ERROR_BOOL);
    })
    .expect("no world is bound");
}

use crate::conversions::{FromFfi, IntoFfi};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use std::ptr::{null, null_mut};
use std::sync::Arc;

use acacia_app::App;
use acacia_loader::AssetLoaderPlugin;

use crate::ffi_types::{
    FfiAudioNotice, FfiAudioOutputFormat, FfiAudioPcmFormat, FfiAudioSpeakerLayout,
};
use acacia_ecs::Phase;
use acacia_ecs::world::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use crate::device::output::{
    acacia_audio_get_mix_format, acacia_audio_get_mix_layout, acacia_audio_get_output_device_id,
    acacia_audio_get_output_device_name, acacia_audio_get_output_error,
    acacia_audio_get_output_format, acacia_audio_output_device_selection_supported,
    acacia_audio_switch_output_device,
};
use crate::events::notices::acacia_audio_poll_notices;
use acacia_audio_clock::DspClock;
use acacia_audio_clock::transport::{RuntimeReceiver, runtime_channel};
use acacia_audio_core::{AudioClip, ChannelMixMatrix, SpeakerLayout};
use acacia_audio_device::{AudioNotice, AudioState};
use acacia_audio_event::AudioPlugin;
use acacia_audio_event::plugin::output::audio_output_switch;
use acacia_audio_io::AudioOutputFormat;
use acacia_audio_io::runtime_control::AudioRuntimeControl;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_mixer::{config::AudioConfig, state::options::PlayOptions};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;

fn offline_app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    app
}

/// An app whose state owns a runtime that never opened a device, the way
/// the plugin leaves it when the host has no output. The receiver keeps
/// the command channel connected.
fn app_with_dead_runtime() -> (
    App,
    AudioRuntimeControl,
    u64,
    RuntimeReceiver<acacia_audio_mixer::state::RuntimeAudioCommand>,
) {
    let config = AudioConfig::default();
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let (command_tx, command_rx) = runtime_channel(4);
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(
        config.physical_voices as usize,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let state = AudioState::from_runtime(
        command_tx,
        Arc::new(DspClock::new(config.sample_rate)),
        AudioDiagnostics::default(),
        reclaim_rx,
        control.clone(),
        generation,
        true,
        &config,
    )
    .unwrap();
    let mut app = App::new();
    app.add_resource(state);
    (app, control, generation, command_rx)
}

/// Runs `f` with `world` bound as the script world.
fn bound<R>(world: &mut World, f: impl FnOnce() -> R) -> R {
    enter_world(world, |_| f()).expect("no world is bound")
}

#[test]
fn fallback_policy_crosses_the_c_abi_without_replacing_the_renderer() {
    use crate::device::output::{
        acacia_audio_get_output_fallback_backend, acacia_audio_set_output_fallback_backend,
    };
    let mut app = offline_app();
    let clock = app.world.resource::<AudioState>().clock_handle();
    let mix = app.world.resource::<AudioState>().mix_format();
    let fallback = || acacia_audio_get_output_fallback_backend();
    assert_eq!(bound(&mut app.world, fallback), 255);
    for backend in acacia_audio_mixer::backend::AudioBackend::ALL {
        bound(&mut app.world, || {
            assert_eq!(
                acacia_audio_set_output_fallback_backend(backend as u8),
                StatusCode::Ok
            );
            assert_eq!(acacia_audio_get_output_fallback_backend(), backend as i32);
        });
        assert_eq!(
            app.world.resource::<AudioState>().output_fallback_backend(),
            Some(backend)
        );
    }
    bound(&mut app.world, || {
        assert_eq!(
            acacia_audio_set_output_fallback_backend(254),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_set_output_fallback_backend(255),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_get_output_fallback_backend(), 255);
    });
    assert_eq!(app.world.resource::<AudioState>().mix_format(), mix);
    assert!(Arc::ptr_eq(
        &clock,
        &app.world.resource::<AudioState>().clock_handle()
    ));
    assert_eq!(acacia_audio_get_output_fallback_backend(), -1);
    assert_ne!(
        acacia_audio_set_output_fallback_backend(255),
        StatusCode::Ok
    );
}

#[test]
fn manual_mode_controls_and_caller_owned_pcm_cross_the_c_abi() {
    use crate::device::output::{
        acacia_audio_get_output_mode, acacia_audio_output_mode_pending, acacia_audio_render,
        acacia_audio_set_output_mode,
    };
    let mut app = offline_app();
    app.world
        .resource::<AudioState>()
        .try_send(acacia_audio_mixer::command::AudioCommand::PlayVoice {
            voice_id: acacia_audio_core::VoiceId(1),
            source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
            clip_data: vec![0.5; 512].into(),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: acacia_audio_mixer::command::VoiceStart::default(),
        })
        .unwrap();
    bound(&mut app.world, || {
        assert_eq!(acacia_audio_get_output_mode(), 1);
        assert_eq!(acacia_audio_output_mode_pending(), 0);
        assert_eq!(
            acacia_audio_set_output_mode(255),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: a null destination with a nonzero count is refused unread.
            unsafe { acacia_audio_render(null_mut(), 2) },
            StatusCode::InvalidArgument
        );
        let mut odd = [7.0; 3];
        assert_eq!(
            // SAFETY: `odd` holds the 3 writable floats passed with it.
            unsafe { acacia_audio_render(odd.as_mut_ptr(), 3) },
            StatusCode::InvalidArgument
        );
        assert_eq!(odd, [7.0; 3]);
    });
    assert_eq!(
        app.world
            .resource::<AudioState>()
            .clock_handle()
            .current_samples(),
        0
    );
    let mut output = [0.0; 34];
    bound(&mut app.world, || {
        assert_eq!(
            // SAFETY: `output` holds the 34 writable floats passed with it.
            unsafe { acacia_audio_render(output.as_mut_ptr(), 34) },
            StatusCode::Ok
        );
    });
    assert!(output.iter().all(|sample| *sample > 0.0));
    assert_eq!(
        app.world
            .resource::<AudioState>()
            .clock_handle()
            .current_samples(),
        17
    );
    assert_eq!(
        app.world.resource::<AudioState>().render(17).unwrap(),
        output
    );
    let previous = output;
    bound(&mut app.world, || {
        assert_eq!(acacia_audio_set_output_mode(1), StatusCode::Ok);
        assert_eq!(acacia_audio_output_mode_pending(), 1);
        assert_ne!(
            // SAFETY: `output` holds the 34 writable floats passed with it.
            unsafe { acacia_audio_render(output.as_mut_ptr(), 34) },
            StatusCode::Ok
        );
    });
    assert_eq!(output, previous);
    app.update();
    bound(&mut app.world, || {
        assert_eq!(acacia_audio_output_mode_pending(), 0);
    });
    app.world
        .resource::<AudioState>()
        .clock_handle()
        .set_paused(true);
    bound(&mut app.world, || {
        assert_eq!(
            // SAFETY: `output` holds the 34 writable floats passed with it.
            unsafe { acacia_audio_render(output.as_mut_ptr(), 34) },
            StatusCode::Ok
        );
    });
    assert_eq!(output, [0.0; 34]);
    assert_eq!(
        app.world
            .resource::<AudioState>()
            .clock_handle()
            .current_samples(),
        34
    );
    bound(&mut app.world, || {
        assert_eq!(
            // SAFETY: a zero count reads and writes nothing.
            unsafe { acacia_audio_render(null_mut(), 0) },
            StatusCode::Ok
        );
    });
    assert_eq!(acacia_audio_get_output_mode(), -1);
    assert_eq!(acacia_audio_output_mode_pending(), 255);
    assert_ne!(
        // SAFETY: `output` holds the 34 writable floats passed with it.
        unsafe { acacia_audio_render(output.as_mut_ptr(), 34) },
        StatusCode::Ok
    );
}

#[test]
fn backend_selection_and_actual_output_backend_cross_the_abi() {
    let (mut app, _control, _generation, _receiver) = app_with_dead_runtime();
    let backend = acacia_audio_mixer::backend::AudioBackend::Alsa;
    app.world
        .resource_mut::<AudioState>()
        .set_output_format(Some(AudioOutputFormat {
            buffering: acacia_audio_mixer::buffering::AudioStreamBuffering {
                requested_frames: Some(256),
                requested_latency_nanos: Some(10_666_666),
                maximum_frames: Some(512),
                target_frames: Some(480),
                prebuffer_frames: Some(0),
                minimum_request_frames: Some(256),
                device_latency_nanos: Some(5_000_000_123),
                ..Default::default()
            },
            backend,
            device_id: "alsa:device".into(),
            device_name: "Selected output".into(),
            sample_rate: 48_000,
            channels: 2,
        }));
    bound(&mut app.world, || {
        let mut format = FfiAudioOutputFormat {
            sample_rate: 0,
            channels: 0,
            backend: 255,
            buffering: acacia_audio_mixer::buffering::AudioStreamBuffering::default().into_ffi(),
        };
        assert_eq!(acacia_audio_get_output_format(Out::from(&mut format)), 1);
        assert_eq!(format.backend, backend as u8);
        let buffering = format.buffering;
        assert_eq!(buffering.present, 379);
        assert_eq!(buffering.requested_frames, 256);
        assert_eq!(buffering.requested_latency_nanos, 10_666_666);
        assert_eq!(buffering.maximum_frames, 512);
        assert_eq!(buffering.target_frames, 480);
        assert_eq!(buffering.prebuffer_frames, 0);
        assert_eq!(buffering.minimum_request_frames, 256);
        assert_eq!(buffering.device_latency_nanos, 5_000_000_123);
        assert_eq!(
            // SAFETY: a null id with length 0 reads nothing.
            unsafe { acacia_audio_switch_output_device(null(), 0, backend as u8) },
            StatusCode::Ok
        );
    });
    let request = app
        .world
        .resource_mut::<AudioState>()
        .take_output_request()
        .unwrap();
    assert_eq!(request.backend, Some(backend));
    assert!(request.device.is_none());
    bound(&mut app.world, || {
        for invalid in [10, 254] {
            assert_eq!(
                // SAFETY: a null id with length 0 reads nothing.
                unsafe { acacia_audio_switch_output_device(null(), 0, invalid) },
                StatusCode::InvalidArgument
            );
        }
        let foreign = b"wasapi:device";
        assert_eq!(
            // SAFETY: the device id points at its own bytes.
            unsafe {
                acacia_audio_switch_output_device(
                    foreign.as_ptr(),
                    foreign.len() as i32,
                    backend as u8,
                )
            },
            StatusCode::InvalidArgument
        );
    });
    assert!(
        app.world
            .resource_mut::<AudioState>()
            .take_output_request()
            .is_none()
    );
}

#[test]
fn configured_mixer_layout_renders_offline_and_crosses_the_abi() {
    for layout in [
        SpeakerLayout::surround_7_1_4(),
        SpeakerLayout::discrete(64).unwrap(),
    ] {
        let mut app = App::new();
        app.add_resource(AudioConfig {
            mix_layout: Some(layout.clone()),
            ..Default::default()
        });
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        let mut value = FfiAudioSpeakerLayout {
            channels: 0,
            speaker_count: 0,
            speakers: [0; 18],
        };
        bound(&mut app.world, || {
            assert_eq!(acacia_audio_get_mix_layout(Out::from(&mut value)), 1);
            assert_eq!(acacia_audio_get_mix_layout(Out::null()), -1);
        });
        assert_eq!(SpeakerLayout::from_ffi(value).unwrap(), layout);
        let state = app.world.resource_mut::<AudioState>();
        assert_eq!(
            state.mix_format().unwrap().channels as usize,
            layout.channels()
        );
        let source = AudioClip::buffered(vec![0.5; 128].into(), 48_000, 1, 128, 0.0);
        let mut gains = vec![0.0; layout.channels()];
        gains[layout.channels() - 1] = 0.75;
        state
            .play(
                &source,
                &PlayOptions {
                    mix_matrix: Some(
                        ChannelMixMatrix::new(1, layout.channels() as u16, gains).unwrap(),
                    ),
                    ..Default::default()
                },
            )
            .unwrap();
        app.update();
        let output = app.world.resource::<AudioState>().render(32).unwrap();
        assert_eq!(output.len(), 32 * layout.channels());
        for frame in output.chunks_exact(layout.channels()) {
            assert!(frame[..frame.len() - 1].iter().all(|sample| *sample == 0.0));
            assert!((frame[frame.len() - 1] - 0.375).abs() < 1e-6);
        }
        assert_eq!(acacia_audio_get_mix_layout(Out::from(&mut value)), -1);
    }
}

/// The two-call text protocol: the length first, then the bytes.
fn text(read: unsafe extern "C" fn(*mut u8, i32) -> i32) -> String {
    // SAFETY: a null buffer with capacity 0 only asks for the length.
    let len = unsafe { read(null_mut(), 0) };
    assert!(len >= 0, "text length read failed");
    let mut bytes = vec![0u8; len as usize];
    // SAFETY: `bytes` is writable for the `len` bytes passed with it.
    assert_eq!(unsafe { read(bytes.as_mut_ptr(), len) }, len);
    String::from_utf8(bytes).unwrap()
}

fn format() -> Result<Option<(u32, u16)>, ()> {
    let mut out = FfiAudioOutputFormat {
        sample_rate: 0,
        channels: 0,
        backend: 0,
        buffering: acacia_audio_mixer::buffering::AudioStreamBuffering::default().into_ffi(),
    };
    match acacia_audio_get_output_format(Out::from(&mut out)) {
        1 => Ok(Some((out.sample_rate, out.channels))),
        0 => Ok(None),
        _ => Err(()),
    }
}

fn switch(device: &str) -> StatusCode {
    // SAFETY: the device id points at its own UTF-8 bytes.
    unsafe { acacia_audio_switch_output_device(device.as_ptr(), device.len() as i32, 255) }
}

/// The kinds of the managed notices queued so far.
fn managed_kinds() -> Vec<u32> {
    let mut batch = [FfiAudioNotice {
        input_session: 0,
        kind: 0,
        instance: 0,
        index: 0,
        bar: 0,
        beat: 0.0,
        dsp_sample: 0,
        sample_rate: 0,
        position: 0.0,
    }; 8];
    // SAFETY: `batch` holds 8 writable notices.
    let count = unsafe { acacia_audio_poll_notices(batch.as_mut_ptr(), 8) };
    assert!(count >= 0);
    batch[..count as usize]
        .iter()
        .map(|notice| notice.kind)
        .collect()
}

#[test]
fn a_manual_output_reports_no_device_and_preserves_rendering_after_a_failed_switch() {
    let mut app = offline_app();
    bound(&mut app.world, || {
        assert_eq!(format(), Ok(None));
        assert_eq!(acacia_audio_output_device_selection_supported(), 1);
        assert_eq!(text(acacia_audio_get_output_device_id), "");
        assert_eq!(text(acacia_audio_get_output_device_name), "");
        assert_eq!(text(acacia_audio_get_output_error), "");
        assert_eq!(acacia_audio_get_output_format(Out::null()), -1);

        // The unavailable device is refused between frames, then reaches scripts.
        assert_eq!(switch("acacia-test:no-such-device"), StatusCode::Ok);
    });
    app.update();
    assert!(bound(&mut app.world, managed_kinds).is_empty());
    app.update();
    bound(&mut app.world, || {
        assert_eq!(managed_kinds(), [10]);
        assert!(text(acacia_audio_get_output_error).contains("acacia-test:no-such-device"));
        assert_eq!(format(), Ok(None));
    });
    assert!(app.world.resource::<AudioState>().render(17).is_ok());
}

#[test]
fn mixer_format_is_available_offline_and_independent_of_the_hardware_format() {
    let mut app = offline_app();
    let mut mix = FfiAudioPcmFormat {
        sample_rate: 0,
        channels: 0,
    };
    enter_world(&mut app.world, |scope| {
        assert_eq!(acacia_audio_get_mix_format(Out::from(&mut mix)), 1);
        assert_eq!((mix.sample_rate, mix.channels), (48_000, 2));
        scope.with_mut(|world| {
            world
                .resource_mut::<AudioState>()
                .set_output_format(Some(AudioOutputFormat {
                    buffering: Default::default(),
                    backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
                    device_id: "test:converted".into(),
                    device_name: "Converted output".into(),
                    sample_rate: 44_100,
                    channels: 6,
                }));
        });
        assert_eq!(acacia_audio_get_mix_format(Out::from(&mut mix)), 1);
        assert_eq!((mix.sample_rate, mix.channels), (48_000, 2));
        assert_eq!(format(), Ok(Some((44_100, 6))));
        assert_eq!(acacia_audio_get_mix_format(Out::null()), -1);
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_get_mix_format(Out::from(&mut mix)), -1);
    assert_eq!((mix.sample_rate, mix.channels), (48_000, 2));
}

#[test]
fn a_state_without_a_runtime_refuses_the_switch() {
    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let mut world = World::new();
    world.insert_resource(AudioState::new(sender, &AudioConfig::default()));
    bound(&mut world, || {
        let mut mix = FfiAudioPcmFormat {
            sample_rate: 123,
            channels: 7,
        };
        assert_eq!(acacia_audio_get_mix_format(Out::from(&mut mix)), 0);
        assert_eq!((mix.sample_rate, mix.channels), (123, 7));
        let mut layout = FfiAudioSpeakerLayout {
            channels: 7,
            speaker_count: 0,
            speakers: [0; 18],
        };
        assert_eq!(acacia_audio_get_mix_layout(Out::from(&mut layout)), 0);
        assert_eq!(layout.channels, 7);

        assert_eq!(
            // SAFETY: a null id with length 0 reads nothing.
            unsafe { acacia_audio_switch_output_device(null(), 0, 255) },
            StatusCode::InvalidArgument
        );
        assert_eq!(text(acacia_audio_get_output_error), "");
    });
}

#[test]
fn a_missing_device_keeps_its_text_and_an_open_output_crosses_with_its_format() {
    let (mut app, _control, _generation, _rx) = app_with_dead_runtime();
    app.add_event::<AudioNotice>();
    app.add_system(Phase::EarlyUpdate, audio_output_switch);

    bound(&mut app.world, || {
        // Bad ids fail before anything queues.
        assert_eq!(switch(" "), StatusCode::InvalidArgument);
        assert_eq!(
            // SAFETY: the export refuses the negative length before any read.
            unsafe { acacia_audio_switch_output_device(b"x".as_ptr(), -1, 255) },
            StatusCode::InvalidArgument
        );
        assert_eq!(text(acacia_audio_get_output_error), "");

        assert_eq!(switch("acacia-test:no-such-device"), StatusCode::Ok);
    });
    app.update();
    bound(&mut app.world, || {
        let error = text(acacia_audio_get_output_error);
        assert!(error.contains("acacia-test:no-such-device"), "{error}");
        assert_eq!(format(), Ok(None));
    });

    app.world
        .resource_mut::<AudioState>()
        .set_output_format(Some(AudioOutputFormat {
            buffering: Default::default(),
            backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
            device_id: "acacia-test:open".into(),
            device_name: "Open (ünïcode)".into(),
            sample_rate: 44_100,
            channels: 6,
        }));
    bound(&mut app.world, || {
        assert_eq!(format(), Ok(Some((44_100, 6))));
        assert_eq!(text(acacia_audio_get_output_device_id), "acacia-test:open");
        assert_eq!(text(acacia_audio_get_output_device_name), "Open (ünïcode)");
    });
}

#[test]
fn unavailable_state_reports_failure_on_every_export_without_writing() {
    assert_eq!(format(), Err(()));
    assert_eq!(acacia_audio_output_device_selection_supported(), 255);
    assert_eq!(
        // SAFETY: a null buffer with capacity 0 only asks for the length.
        unsafe { acacia_audio_get_output_device_id(null_mut(), 0) },
        -1
    );
    assert_eq!(
        // SAFETY: a null buffer with capacity 0 only asks for the length.
        unsafe { acacia_audio_get_output_device_name(null_mut(), 0) },
        -1
    );
    // SAFETY: a null buffer with capacity 0 only asks for the length.
    assert_eq!(unsafe { acacia_audio_get_output_error(null_mut(), 0) }, -1);
    assert_eq!(
        // SAFETY: a null id with length 0 reads nothing.
        unsafe { acacia_audio_switch_output_device(null(), 0, 255) },
        StatusCode::InternalError
    );
}

#[test]
fn selection_capability_expires_with_the_output_runtime() {
    let (mut app, control, generation, _rx) = app_with_dead_runtime();
    bound(&mut app.world, || {
        assert_eq!(acacia_audio_output_device_selection_supported(), 0);
        control
            .output_selection_supported
            .store(true, std::sync::atomic::Ordering::Release);
        assert_eq!(acacia_audio_output_device_selection_supported(), 1);
        control.retire(generation);
        assert_eq!(acacia_audio_output_device_selection_supported(), 0);
    });
}

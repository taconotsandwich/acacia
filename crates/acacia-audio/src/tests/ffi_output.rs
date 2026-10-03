use std::ptr::{null, null_mut};

use acacia_ecs::Phase;
use acacia_ecs::world::World;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{
    FfiAudioNotice, FfiAudioOutputFormat, FfiAudioPcmFormat, FfiAudioSpeakerLayout, StatusCode,
};

use crate::ffi::{
    acacia_audio_get_mix_format, acacia_audio_get_mix_layout, acacia_audio_get_output_device_id,
    acacia_audio_get_output_device_name, acacia_audio_get_output_error,
    acacia_audio_get_output_format, acacia_audio_output_device_selection_supported,
    acacia_audio_poll_notices, acacia_audio_switch_output_device,
};
use crate::output::AudioOutputFormat;
use crate::plugin::output::audio_output_switch;
use crate::plugin::output::tests::{app_with_dead_runtime, offline_app};
use crate::{
    AudioClip, AudioConfig, AudioNoOutputSink, AudioNotice, AudioPlugin, AudioState,
    ChannelMixMatrix, PlayOptions, SpeakerLayout,
};

/// Runs `f` with `world` bound as the script world.
fn bound<R>(world: &mut World, f: impl FnOnce() -> R) -> R {
    enter_world(world, |_| f()).expect("no world is bound")
}

#[test]
fn backend_selection_and_actual_output_backend_cross_the_abi() {
    let (mut app, _control, _generation, _receiver) = app_with_dead_runtime();
    let backend = crate::AudioBackend::Alsa;
    app.world
        .resource_mut::<AudioState>()
        .set_output_format(Some(AudioOutputFormat {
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
        };
        assert_eq!(acacia_audio_get_output_format(Out::from(&mut format)), 1);
        assert_eq!(format.backend, backend as u8);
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
        let mut app = acacia_app::App::new();
        app.add_resource(AudioConfig {
            mix_layout: Some(layout.clone()),
            ..Default::default()
        });
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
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
        assert_eq!(SpeakerLayout::try_from(value).unwrap(), layout);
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
        let output = app.world.resource_mut::<AudioNoOutputSink>().render(32);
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
fn a_disabled_output_reports_nothing_open_and_fails_the_default_request() {
    let mut app = offline_app();
    bound(&mut app.world, || {
        assert_eq!(format(), Ok(None));
        assert_eq!(acacia_audio_output_device_selection_supported(), 0);
        assert_eq!(text(acacia_audio_get_output_device_id), "");
        assert_eq!(text(acacia_audio_get_output_device_name), "");
        assert_eq!(text(acacia_audio_get_output_error), "");
        assert_eq!(acacia_audio_get_output_format(Out::null()), -1);

        // An empty id names the host default; the plugin refuses it between
        // frames and the failure reaches managed scripts the frame after.
        assert_eq!(
            // SAFETY: a null id with length 0 reads nothing.
            unsafe { acacia_audio_switch_output_device(null(), 0, 255) },
            StatusCode::Ok
        );
    });
    app.update();
    assert!(bound(&mut app.world, managed_kinds).is_empty());
    app.update();
    bound(&mut app.world, || {
        assert_eq!(managed_kinds(), [10]);
        assert_eq!(
            text(acacia_audio_get_output_error),
            "audio device error: audio output is disabled"
        );
        assert_eq!(format(), Ok(None));
    });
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
                    backend: crate::AudioBackend::CoreAudio,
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
            backend: crate::AudioBackend::CoreAudio,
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

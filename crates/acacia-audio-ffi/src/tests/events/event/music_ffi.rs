use super::*;
use acacia_app::App;
use acacia_audio_clock::Fade;
use acacia_audio_clock::Quantization;
use acacia_audio_device::AudioState;
use acacia_audio_event::{AudioEvents, AudioPlugin};
use acacia_audio_event_model::{AudioEventDefinition, Instrument, StealingMode};
use acacia_audio_event_model::{Timeline, stinger::Stinger, stinger::StingerTable};
use acacia_audio_mixer::config::AudioConfig;
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::ptr::null_mut;
use std::sync::Arc;

fn music_app() -> (App, acacia_audio_core::AudioEventId) {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    let mut events = AudioEvents::new(&app.world.resource::<AudioState>(), 8, 7).unwrap();
    let definition = AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "music".into(),
        bus: "Master".into(),
        priority: 128,
        max_instances: 8,
        stealing: StealingMode::Oldest,
        instrument: Instrument::Single {
            clip: "tone".into(),
        },
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline {
            stingers: StingerTable {
                entries: vec![Stinger {
                    trigger: "hit".into(),
                    event: "hit".into(),
                    sync: Default::default(),
                    dont_repeat_seconds: 0.0,
                }],
            },
            ..Default::default()
        },
        fade_in: Fade::NONE,
        fade_out: Fade::NONE,
    };
    let event = events.create(Arc::new(definition)).unwrap();
    app.add_resource(events);
    (app, event)
}

#[test]
fn a_trigger_crosses_the_c_abi() {
    let (mut app, event) = music_app();

    enter_world(&mut app.world, |_| {
        // SAFETY: `b"hit"` holds 3 readable bytes.
        unsafe {
            assert_ne!(
                acacia_audio_music_post_trigger(event.0, b"hit".as_ptr(), 3),
                StatusCode::Ok,
                "the event has not started"
            );
        }
    })
    .expect("no world is bound");
    app.world
        .resource_mut::<AudioEvents>()
        .start(event, Quantization::Immediate)
        .unwrap();
    enter_world(&mut app.world, |_| {
        // SAFETY: each pointer passed below is readable for the length beside
        // it.
        unsafe {
            assert_eq!(
                acacia_audio_music_post_trigger(event.0, b"hit".as_ptr(), 3),
                StatusCode::Ok
            );
            assert_ne!(
                acacia_audio_music_post_trigger(event.0, b"none".as_ptr(), 4),
                StatusCode::Ok
            );
            assert_ne!(
                acacia_audio_music_post_trigger(event.0, [0xff_u8].as_ptr(), 1),
                StatusCode::Ok
            );
        }
    })
    .expect("no world is bound");
    let events = app.world.resource::<AudioEvents>();
    assert!(events.trigger_status(event, "hit").unwrap().pending);
}

fn status_of(event: u32, trigger: &[u8]) -> (StatusCode, FfiAudioMusicTriggerStatus) {
    let mut status = FfiAudioMusicTriggerStatus {
        last_start_sample: 7,
        pending: 7,
        has_last_start: 7,
        has_error: 7,
    };
    // SAFETY: `trigger` is readable for the length passed beside it.
    let code = unsafe {
        acacia_audio_music_get_trigger_status(
            event,
            trigger.as_ptr(),
            trigger.len() as i32,
            Out::from(&mut status),
        )
    };
    (code, status)
}

#[test]
fn a_trigger_status_crosses_the_c_abi() {
    let (mut app, event) = music_app();
    app.world
        .resource_mut::<AudioEvents>()
        .start(event, Quantization::Immediate)
        .unwrap();
    enter_world(&mut app.world, |_| {
        let (code, never_posted) = status_of(event.0, b"hit");
        assert_eq!(code, StatusCode::Ok);
        assert_eq!(
            (
                never_posted.last_start_sample,
                never_posted.pending,
                never_posted.has_last_start,
                never_posted.has_error,
            ),
            (0, 0, 0, 0)
        );
        // SAFETY: `b"hit"` holds 3 readable bytes.
        unsafe {
            assert_eq!(
                acacia_audio_music_post_trigger(event.0, b"hit".as_ptr(), 3),
                StatusCode::Ok
            );
        }
        let (code, posted) = status_of(event.0, b"hit");
        assert_eq!(code, StatusCode::Ok);
        assert_eq!((posted.pending, posted.has_last_start), (1, 0));
        // SAFETY: a null buffer with capacity 0 only asks for the length.
        unsafe {
            assert_eq!(
                acacia_audio_music_get_trigger_error(event.0, b"hit".as_ptr(), 3, null_mut(), 0),
                0
            );
            assert_eq!(
                acacia_audio_music_get_trigger_error(
                    event.0 + 1,
                    b"hit".as_ptr(),
                    3,
                    null_mut(),
                    0
                ),
                -1,
                "an unknown event has no status to read"
            );
            assert_eq!(
                acacia_audio_music_get_trigger_error(event.0, [0xff_u8].as_ptr(), 1, null_mut(), 0),
                -1,
                "a trigger name is UTF-8"
            );
            assert_eq!(
                acacia_audio_music_get_trigger_status(event.0, b"hit".as_ptr(), 3, Out::null()),
                StatusCode::InvalidArgument
            );
        }
        assert_ne!(status_of(event.0 + 1, b"hit").0, StatusCode::Ok);
        assert_ne!(status_of(event.0, &[0xff]).0, StatusCode::Ok);
    })
    .expect("no world is bound");
}

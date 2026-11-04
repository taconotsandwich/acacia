use super::*;
use crate::event::{Stinger, StingerTable, Timeline};
use crate::{
    AudioConfig, AudioEventDefinition, AudioEvents, AudioPlugin, AudioState, Fade, Instrument,
    Quantization, StealingMode,
};
use acacia_app::App;
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Arc;

#[test]
fn a_trigger_crosses_the_c_abi() {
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

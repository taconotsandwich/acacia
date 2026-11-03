use super::*;
use crate::event::{ParameterDefinition, ParameterFlags, ParameterKind, Timeline};
use crate::{
    AudioConfig, AudioEventDefinition, AudioEvents, AudioPlugin, AudioState, Fade, Instrument,
    StealingMode,
};
use acacia_app::App;
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Arc;

#[test]
fn owner_scope_crosses_the_c_abi() {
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
        name: "owner".into(),
        bus: "Master".into(),
        priority: 128,
        max_instances: 8,
        stealing: StealingMode::Oldest,
        instrument: Instrument::Single {
            clip: "tone".into(),
        },
        parameters: vec![ParameterDefinition {
            name: "gain".into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 1.0,
                default: 1.0,
            },
            flags: ParameterFlags::OWNER,
        }],
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: Fade::NONE,
        fade_out: Fade::NONE,
    };
    let event = events.create(Arc::new(definition)).unwrap();
    app.add_resource(events);

    let name = b"gain";
    let mut owner = 0;
    let mut other = 0;
    enter_world(&mut app.world, |_| {
        assert_eq!(
            acacia_audio_sync_register_owner(Out::from(&mut owner)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_sync_set_owner_budget(0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_sync_set_owner_budget(1), StatusCode::Ok);
        assert_ne!(
            acacia_audio_sync_register_owner(Out::from(&mut other)),
            StatusCode::Ok
        );
        assert_eq!(other, 0);
        assert!(acacia_audio_sync_owner_live(owner));
        assert_eq!(
            acacia_audio_sync_set_event_owner(event.0, owner),
            StatusCode::Ok
        );

        // SAFETY: `name` holds 4 readable bytes.
        unsafe {
            assert_eq!(
                acacia_audio_sync_set_owner_parameter(owner, name.as_ptr(), 4, 0.25),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_sync_get_owner_parameter(owner, name.as_ptr(), 4),
                0.25
            );
            assert_eq!(
                acacia_audio_sync_clear_owner_parameter(owner, name.as_ptr(), 4),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_sync_get_owner_parameter(owner, name.as_ptr(), 4),
                1.0
            );
        }

        assert_eq!(acacia_audio_sync_release_owner(owner), StatusCode::Ok);
        assert!(!acacia_audio_sync_owner_live(owner));
        // A released owner reads the shared fallback; a name nothing declared does not resolve.
        // SAFETY: `name` and `b"none"` each hold 4 readable bytes.
        unsafe {
            assert_eq!(
                acacia_audio_sync_get_owner_parameter(owner, name.as_ptr(), 4),
                1.0
            );
            assert!(acacia_audio_sync_get_owner_parameter(owner, b"none".as_ptr(), 4).is_nan());
            assert_ne!(
                acacia_audio_sync_set_owner_parameter(owner, name.as_ptr(), 4, 0.5),
                StatusCode::Ok
            );
        }
    })
    .expect("no world is bound");
}

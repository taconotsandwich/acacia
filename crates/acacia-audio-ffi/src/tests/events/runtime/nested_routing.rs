use super::{Harness, definition};
use crate::events::event::acacia_audio_event_get_bus;
use crate::events::event::acacia_audio_event_get_inherit_bus;
use crate::events::event::acacia_audio_event_set_inherit_bus;
use acacia_audio_clock::Quantization;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_event::AudioEvents;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::sync::Arc;

fn harness() -> Harness {
    let config = AudioMixerSettings {
        buses: vec![
            AudioBusConfig {
                name: "Parent".into(),
                id: Some(1),
                volume_db: -6.020_6,
                effects: vec![AudioEffectConfig::Gain { gain_db: 0.0 }],
                ..Default::default()
            },
            AudioBusConfig {
                name: "Child".into(),
                id: Some(2),
                volume_db: -12.041_2,
                effects: vec![AudioEffectConfig::Gain { gain_db: 0.0 }],
                ..Default::default()
            },
            AudioBusConfig {
                name: "Return".into(),
                id: Some(3),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mut h = Harness::with_config(config, 32);
    h.clip("tone", 96_000);
    h
}

fn parent(path: &str) -> AudioEventDefinition {
    let mut definition = reference("root", path);
    definition.bus = "Parent".into();
    let Instrument::Nested { inherit_bus, .. } = &mut definition.instrument else {
        unreachable!()
    };
    *inherit_bus = true;
    definition
}

fn leaf() -> AudioEventDefinition {
    let mut leaf = definition(Instrument::Single { clip: "tone".into() });
    leaf.bus = "Child".into();
    leaf
}

fn asset(h: &mut Harness, path: &str, definition: AudioEventDefinition) {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(definition));
    h.definitions.insert(path.into(), handle);
}

fn reference(name: &str, path: &str) -> AudioEventDefinition {
    let mut definition = definition(Instrument::Nested {
        inherit_bus: false,
        inherit_parameters: false,
        event: path.into(),
        parameters: Default::default(),
    });
    definition.name = name.into();
    definition
}

#[test]
fn nested_bus_inheritance_ffi_reports_effective_route_and_rejects_active_changes() {
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut h = harness();
    asset(&mut h, "leaf", leaf());
    let root = h.events.create(Arc::new(parent("leaf"))).unwrap();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(std::mem::replace(
        &mut h.events,
        AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap(),
    ));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_event_get_inherit_bus(root.raw()), 1);
        assert_eq!(
            acacia_audio_event_set_inherit_bus(root.raw(), 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_set_inherit_bus(root.raw(), 0), StatusCode::Ok);
        assert_eq!(acacia_audio_event_get_inherit_bus(root.raw()), 0);
        assert_eq!(acacia_audio_event_set_inherit_bus(root.raw(), 1), StatusCode::Ok);
    })
    .expect("no world is bound");
    h.events = world.remove_resource::<AudioEvents>().unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    world.insert_resource(std::mem::replace(
        &mut h.events,
        AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap(),
    ));
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_event_set_inherit_bus(root.raw(), 0),
            StatusCode::InvalidArgument
        );
        let mut name = [0; 6];
        // SAFETY: `name` holds 6 writable bytes.
        let copied = unsafe { acacia_audio_event_get_bus(child.raw(), name.as_mut_ptr(), 6) };
        assert_eq!(copied, 6);
        assert_eq!(&name, b"Parent");
        // SAFETY: a null output with zero capacity only queries the length.
        let length = unsafe { acacia_audio_event_get_bus(child.raw(), std::ptr::null_mut(), 0) };
        assert_eq!(length, 6);
        assert_eq!(acacia_audio_event_get_inherit_bus(child.raw()), u8::MAX);
    })
    .expect("no world is bound");
}

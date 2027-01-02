use super::{Harness, definition};
use crate::events::event::acacia_audio_event_get_inherit_parameters;
use crate::events::event::acacia_audio_event_set_inherit_parameters;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_event::AudioEvents;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::sync::Arc;

fn continuous(name: &str, default: f32) -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: name.into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default,
        },
        flags: AudioEventParameterFlags::empty(),
    }
}

fn parent(parameters: Vec<AudioEventParameterInfo>) -> AudioEventDefinition {
    let mut definition = reference("root", "leaf");
    let Instrument::Nested { inherit_parameters, .. } = &mut definition.instrument else {
        unreachable!()
    };
    *inherit_parameters = true;
    definition.parameters = parameters;
    definition
}

fn leaf(parameters: Vec<AudioEventParameterInfo>) -> AudioEventDefinition {
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.parameters = parameters;
    definition
}

fn asset(h: &mut Harness, path: &str, definition: AudioEventDefinition) {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(definition));
    h.definitions.insert(path.into(), handle);
}

fn begin(h: &mut Harness, definition: AudioEventDefinition) -> AudioEventId {
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    id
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
fn nested_parameter_inheritance_ffi_validates_flags_and_applies_live_changes() {
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    asset(&mut h, "leaf", leaf(vec![continuous("gain", 0.2)]));
    let root = begin(&mut h, parent(vec![continuous("gain", 0.75)]));
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(std::mem::replace(
        &mut h.events,
        AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap(),
    ));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_event_get_inherit_parameters(root.raw()), 1);
        assert_eq!(
            acacia_audio_event_set_inherit_parameters(root.raw(), 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_get_inherit_parameters(root.raw()), 1);
        assert_eq!(acacia_audio_event_get_inherit_parameters(child.raw()), u8::MAX);
        assert_eq!(
            acacia_audio_event_set_inherit_parameters(child.raw(), 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_set_inherit_parameters(root.raw(), 0), StatusCode::Ok);
        assert_eq!(acacia_audio_event_get_inherit_parameters(root.raw()), 0);
    })
    .expect("no world is bound");
    h.events = world.remove_resource::<AudioEvents>().unwrap();
    h.tick();
    assert_eq!(h.events.parameter(child, "gain"), Some(0.2));
}

use super::{Harness, definition};
use crate::events::event::acacia_audio_event_get_asset_reference;
use crate::events::event::acacia_audio_event_get_child;
use crate::events::event::acacia_audio_event_get_parent;
use crate::events::event::acacia_audio_event_release;
use crate::events::notices::acacia_audio_event_get_marker_name;
use crate::events::notices::drain_audio_engine_events;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_event::AudioEvents;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::sync::Arc;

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

#[test]
fn nested_ffi_ownership_and_final_markers_survive_child_cleanup() {
    use acacia_events::{ArenaReader, EventId};
    use acacia_ffi_abi::Out;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut h = Harness::new(8);
    h.clip("tone", 48);
    let mut leaf = definition(Instrument::Single { clip: "tone".into() });
    leaf.timeline.markers.push(Marker {
        name: "final cue".into(),
        position_seconds: 0.0005,
    });
    asset(&mut h, "leaf", leaf);
    let root = begin(&mut h, reference("root", "leaf"));
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(std::mem::replace(
        &mut h.events,
        AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap(),
    ));
    world.insert_resource(BeatClock::new(h.engine.clock_handle()));
    enter_world(&mut world, |_| {
        let mut id = 0;
        assert_eq!(
            acacia_audio_event_get_child(root.raw(), Out::from(&mut id)),
            StatusCode::Ok
        );
        assert_eq!(id, child.raw());
        assert_eq!(
            acacia_audio_event_get_parent(child.raw(), Out::from(&mut id)),
            StatusCode::Ok
        );
        assert_eq!(id, root.raw());
        assert_eq!(
            acacia_audio_event_get_parent(root.raw(), Out::from(&mut id)),
            StatusCode::Ok
        );
        assert_eq!(id, 0);
        assert_eq!(
            acacia_audio_event_get_child(root.raw(), Out::null()),
            StatusCode::InvalidArgument
        );
        let mut reference = [0; 4];
        // SAFETY: `reference` holds 4 writable bytes.
        let copied = unsafe { acacia_audio_event_get_asset_reference(child.raw(), reference.as_mut_ptr(), 4) };
        assert_eq!(copied, 4);
        assert_eq!(&reference, b"leaf");
        assert_eq!(acacia_audio_event_release(child.raw()), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
    h.events = world.remove_resource::<AudioEvents>().unwrap();
    h.render(96);
    h.tick();
    assert!(h.events.instance(child).is_none());
    world.insert_resource(std::mem::replace(
        &mut h.events,
        AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap(),
    ));
    world.insert_resource(std::mem::replace(&mut h.queue, acacia_events::EngineEventQueue::new()));
    let mut name = [0; 9];
    let ((notices, arena), copied) = enter_world(&mut world, |_| {
        // SAFETY: `name` holds 9 writable bytes.
        let copied = unsafe { acacia_audio_event_get_marker_name(child.raw(), 0, name.as_mut_ptr(), 9) };
        (drain_audio_engine_events(), copied)
    })
    .expect("no world is bound");
    assert!(!notices.is_empty());
    assert!(notices.iter().any(|notice| {
        if notice.event_id != EventId::AUDIO_MARKER.0 || notice.u32_0 != child.raw() || notice.u64_aux != 24 {
            return false;
        }
        let s = notice.payload_offset as usize;
        let e = s + notice.payload_len as usize;
        ArenaReader::new(&arena[s..e]).read_str() == Some("final cue")
    }));
    assert!(
        notices
            .iter()
            .any(|n| n.event_id == EventId::AUDIO_EVENT_STOPPED.0 && n.u32_0 == child.raw() && n.u32_1 == 1)
    );
    assert_eq!(copied, 9);
    assert_eq!(&name, b"final cue");
    h.events = world.remove_resource::<AudioEvents>().unwrap();
    h.tick();
    assert_eq!(h.events.retired_definition_count(), 0);
}

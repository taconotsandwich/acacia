use super::{Harness, definition};
use crate::events::event::acacia_audio_event_get_asset_reference;
use crate::events::event::acacia_audio_event_is_released;
use crate::events::event::acacia_audio_event_is_runtime_owned;
use crate::events::event::acacia_audio_event_release;
use crate::events::event::acacia_audio_event_start;
use crate::events::notices::acacia_audio_event_get_marker_name;
use crate::events::notices::drain_audio_engine_events;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_event::AudioEvents;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::sync::Arc;

fn asset(h: &mut Harness, path: &str, data: AudioEventDefinition) -> Arc<AudioEventDefinition> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(data));
    let data = handle.get().unwrap();
    h.definitions.insert(path.into(), handle);
    Arc::clone(acacia_audio_event_model::engine::event_definition(&data))
}

fn launch(event: &str) -> AudioEventDefinition {
    command(EventCommand::StartEvent {
        event: event.into(),
        parameters: Default::default(),
    })
}

fn begin(h: &mut Harness, data: AudioEventDefinition) -> AudioEventId {
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    id
}

fn launched(h: &Harness, path: &str) -> AudioEventId {
    h.events
        .inspect_events()
        .instances
        .into_iter()
        .find(|instance| instance.asset_reference.as_deref() == Some(path))
        .unwrap()
        .id
}

fn command(action: EventCommand) -> AudioEventDefinition {
    let mut data = definition(Instrument::Command { command: action });
    data.name = "command".into();
    data.max_instances = 32;
    data
}

#[test]
fn command_launched_programmer_remains_accessible_through_ffi_until_completion() {
    use acacia_events::EventId;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut h = Harness::new(8);
    h.clip("tone", 48);
    let mut data = definition(Instrument::Programmer {
        name: "dialogue".into(),
    });
    data.timeline.markers.push(Marker {
        name: "cue".into(),
        position_seconds: 0.0005,
    });
    asset(&mut h, "dialogue", data);
    let source = begin(&mut h, launch("dialogue"));
    h.events.release(source).unwrap();
    h.tick();
    let target = launched(&h, "dialogue");
    let mut world = acacia_ecs::World::new();
    world.insert_resource(std::mem::replace(
        &mut h.events,
        AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap(),
    ));
    world.insert_resource(std::mem::replace(&mut h.queue, acacia_events::EngineEventQueue::new()));
    world.insert_resource(BeatClock::new(h.engine.clock_handle()));
    let mut reference = [0; 8];
    let (notices, copied) = enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_event_is_runtime_owned(target.raw()), 1);
        assert_eq!(acacia_audio_event_is_released(target.raw()), 0);
        assert_eq!(acacia_audio_event_release(target.raw()), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_event_start(target.raw(), 0, 1),
            StatusCode::InvalidArgument
        );
        // SAFETY: `reference` holds 8 writable bytes.
        unsafe {
            (
                drain_audio_engine_events().0,
                acacia_audio_event_get_asset_reference(target.raw(), reference.as_mut_ptr(), 8),
            )
        }
    })
    .expect("no world is bound");
    assert!(
        notices
            .iter()
            .any(|notice| notice.event_id == EventId::AUDIO_PROGRAMMER_REQUEST.0 && notice.u32_0 == target.raw())
    );
    assert_eq!(copied, 8);
    assert_eq!(&reference, b"dialogue");
    h.events = world.remove_resource::<AudioEvents>().unwrap();
    h.events
        .set_programmer_clip(target, &h.clips["tone"].get().unwrap())
        .unwrap();
    h.tick();
    h.render(96);
    h.tick();
    assert!(h.events.instance(target).is_none());
    world.insert_resource(std::mem::replace(
        &mut h.events,
        AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap(),
    ));
    world.insert_resource(std::mem::replace(&mut h.queue, acacia_events::EngineEventQueue::new()));
    let mut marker = [0; 3];
    let (notices, copied, owned) = enter_world(&mut world, |_| {
        // SAFETY: `marker` holds 3 writable bytes.
        let copied = unsafe { acacia_audio_event_get_marker_name(target.raw(), 0, marker.as_mut_ptr(), 3) };
        (
            drain_audio_engine_events().0,
            copied,
            acacia_audio_event_is_runtime_owned(target.raw()),
        )
    })
    .expect("no world is bound");
    assert!(
        notices
            .iter()
            .any(|n| n.event_id == EventId::AUDIO_EVENT_STOPPED.0 && n.u32_0 == target.raw() && n.u32_1 == 1)
    );
    assert_eq!(copied, 3);
    assert_eq!(&marker, b"cue");
    assert_eq!(owned, u8::MAX);
}

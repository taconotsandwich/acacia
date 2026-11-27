use super::{Harness, definition};
use crate::events::event::acacia_audio_event_get_asset_reference;
use crate::events::event::acacia_audio_event_is_released;
use crate::events::event::acacia_audio_event_is_runtime_owned;
use crate::events::event::acacia_audio_event_release;
use crate::events::event::acacia_audio_event_start;
use crate::events::notices::acacia_audio_event_get_marker_name;
use crate::events::notices::acacia_audio_poll_notices;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::AudioNotice;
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
    handle.set_loading();
    handle.set_loaded(data);
    let data = handle.get().unwrap();
    h.definitions.insert(path.into(), handle);
    data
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
    use crate::ffi_types::FfiAudioNotice;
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
    assert!(h.events.drain_notices().any(
        |notice| matches!(notice, AudioNotice::ProgrammerRequest { event, .. } if event == target)
    ));
    let mut world = acacia_ecs::World::new();
    world.insert_resource(std::mem::replace(
        &mut h.events,
        AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap(),
    ));
    world.insert_resource(BeatClock::new(h.engine.clock_handle()));
    let empty = FfiAudioNotice {
        input_session: 0,
        kind: 0,
        instance: 0,
        index: 0,
        bar: 0,
        beat: 0.0,
        dsp_sample: 0,
        sample_rate: 0,
        position: 0.0,
    };
    let mut notices = [empty; 16];
    let mut reference = [0; 8];
    let (count, copied) = enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_event_is_runtime_owned(target.0), 1);
        assert_eq!(acacia_audio_event_is_released(target.0), 0);
        assert_eq!(
            acacia_audio_event_release(target.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_start(target.0, 0, 1),
            StatusCode::InvalidArgument
        );
        // SAFETY: `notices` holds 16 writable notices and `reference` 8
        // writable bytes.
        unsafe {
            (
                acacia_audio_poll_notices(notices.as_mut_ptr(), 16),
                acacia_audio_event_get_asset_reference(target.0, reference.as_mut_ptr(), 8),
            )
        }
    })
    .expect("no world is bound");
    assert!(
        notices[..count as usize]
            .iter()
            .any(|notice| notice.kind == 3 && notice.instance == target.0)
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
    let mut marker = [0; 3];
    let (count, copied, owned) = enter_world(&mut world, |_| {
        // SAFETY: `notices` holds 16 writable notices and `marker` 3
        // writable bytes.
        let (count, copied) = unsafe {
            (
                acacia_audio_poll_notices(notices.as_mut_ptr(), 16),
                acacia_audio_event_get_marker_name(target.0, 0, marker.as_mut_ptr(), 3),
            )
        };
        (count, copied, acacia_audio_event_is_runtime_owned(target.0))
    })
    .expect("no world is bound");
    assert!(
        notices[..count as usize]
            .iter()
            .any(|notice| notice.kind == 4 && notice.instance == target.0 && notice.index == 1)
    );
    assert_eq!(copied, 3);
    assert_eq!(&marker, b"cue");
    assert_eq!(owned, u8::MAX);
}

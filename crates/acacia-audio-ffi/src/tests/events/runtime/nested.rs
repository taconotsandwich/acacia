use super::{Harness, definition};
use crate::events::event::acacia_audio_event_get_asset_reference;
use crate::events::event::acacia_audio_event_get_child;
use crate::events::event::acacia_audio_event_get_parent;
use crate::events::event::acacia_audio_event_release;
use crate::events::notices::acacia_audio_event_get_marker_name;
use crate::events::notices::acacia_audio_poll_notices;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::AudioNotice;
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
    handle.set_loading();
    handle.set_loaded(definition);
    h.definitions.insert(path.into(), handle);
}

fn begin(h: &mut Harness, definition: AudioEventDefinition) -> AudioEventId {
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    id
}

#[test]
fn nested_ffi_ownership_and_final_markers_survive_child_cleanup() {
    use crate::ffi_types::FfiAudioNotice;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut h = Harness::new(8);
    h.clip("tone", 48);
    let mut leaf = definition(Instrument::Single {
        clip: "tone".into(),
    });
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
            acacia_audio_event_get_child(root.0, Out::from(&mut id)),
            StatusCode::Ok
        );
        assert_eq!(id, child.0);
        assert_eq!(
            acacia_audio_event_get_parent(child.0, Out::from(&mut id)),
            StatusCode::Ok
        );
        assert_eq!(id, root.0);
        assert_eq!(
            acacia_audio_event_get_parent(root.0, Out::from(&mut id)),
            StatusCode::Ok
        );
        assert_eq!(id, 0);
        assert_eq!(
            acacia_audio_event_get_child(root.0, Out::null()),
            StatusCode::InvalidArgument
        );
        let mut reference = [0; 4];
        // SAFETY: `reference` holds 4 writable bytes.
        let copied =
            unsafe { acacia_audio_event_get_asset_reference(child.0, reference.as_mut_ptr(), 4) };
        assert_eq!(copied, 4);
        assert_eq!(&reference, b"leaf");
        assert_eq!(
            acacia_audio_event_release(child.0),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    h.events = world.remove_resource::<AudioEvents>().unwrap();
    h.render(96);
    h.tick();
    h.tick();
    assert!(h.events.instance(child).is_none());
    assert!(
        h.events
            .drain_notices()
            .any(|notice| matches!(notice, AudioNotice::Marker { event, .. } if event == child))
    );
    world.insert_resource(std::mem::replace(
        &mut h.events,
        AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap(),
    ));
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
    let mut name = [0; 9];
    let (count, copied) = enter_world(&mut world, |_| {
        // SAFETY: `notices` holds 16 writable notices and `name` 9 writable
        // bytes.
        unsafe {
            (
                acacia_audio_poll_notices(notices.as_mut_ptr(), 16),
                acacia_audio_event_get_marker_name(child.0, 0, name.as_mut_ptr(), 9),
            )
        }
    })
    .expect("no world is bound");
    assert!(count > 0);
    assert!(
        notices[..count as usize]
            .iter()
            .any(|notice| notice.kind == 0
                && notice.instance == child.0
                && notice.dsp_sample == 24)
    );
    assert!(
        notices[..count as usize]
            .iter()
            .any(|notice| notice.kind == 4 && notice.instance == child.0 && notice.index == 1)
    );
    assert_eq!(copied, 9);
    assert_eq!(&name, b"final cue");
    h.events = world.remove_resource::<AudioEvents>().unwrap();
    h.tick();
    assert_eq!(h.events.retired_definition_count(), 0);
}

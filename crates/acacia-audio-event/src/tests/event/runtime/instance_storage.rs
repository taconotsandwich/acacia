use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;

fn idle(name: &str) -> AudioEventDefinition {
    let mut data = definition(Instrument::Programmer { name: name.into() });
    data.name = name.into();
    data
}

#[test]
fn event_table_refusal_is_atomic_and_update_reuses_admitted_slots() {
    let mut h = Harness::new(32);
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let next = h.events.next_id;
    memory.set_limit(None, baseline).unwrap();
    assert!(matches!(
        h.events.create(Arc::new(idle("rejected"))),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(h.events.instances.is_empty());
    assert_eq!(h.events.next_id, next);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory.set_limit(None, u64::MAX).unwrap();

    let first = h.events.create(Arc::new(idle("first"))).unwrap();
    let second = h.events.create(Arc::new(idle("second"))).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert_eq!(
        retained - baseline,
        2 * (size_of::<(AudioEventId, crate::event::EventInstance)>()
            + size_of::<(AudioEventId, Arc<AudioEventDefinition>)>()) as u64
    );
    let next = h.events.next_id;
    memory.set_limit(None, retained).unwrap();
    assert!(matches!(
        h.events.create(Arc::new(idle("third"))),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(h.events.next_id, next);
    assert_eq!(h.events.instances.len(), 2);
    assert_eq!(memory.usage(None).reserved_bytes, retained);

    h.events.release(second).unwrap();
    h.events.notices.push(PendingNotice::Marker(AudioMarkerNotice {
        event: first,
        index: 0,
        dsp_sample: 0,
    }));
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(h.events.state(first), EventState::Created);
    assert_eq!(h.events.instances.len(), 1);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    h.events.release(first).unwrap();
    assert!(h.events.instances.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn nested_admission_reserves_space_for_the_parent_temporarily_outside_the_table() {
    let mut h = Harness::new(32);
    let child = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&child);
    acacia_loader::engine::handle_set_loaded(&child, acacia_audio_event_model::AudioEvent::from(idle("child")));
    h.definitions.insert("child".into(), child);
    let mut parent = definition(Instrument::Nested {
        event: "child".into(),
        parameters: Default::default(),
        inherit_parameters: false,
        inherit_bus: false,
    });
    parent.name = "parent".into();
    let parent = h.events.create(Arc::new(parent)).unwrap();
    let idle = h.events.create(Arc::new(idle("idle"))).unwrap();
    let memory = h.audio.memory();
    let retained = memory.usage(None).reserved_bytes;
    h.events.start(parent, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(parent).unwrap().unwrap();
    assert_eq!(h.events.instances.len(), 3);
    assert_eq!(h.events.state(parent), EventState::Playing);
    assert_eq!(h.events.state(idle), EventState::Created);
    assert_eq!(h.events.instance(child).unwrap().parent(), Some(parent));
    assert!(memory.usage(None).reserved_bytes > retained);
    assert_eq!(h.events.instance(parent).unwrap().error(), None);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    h.events.stop(parent, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.tick();
    h.events.release(parent).unwrap();
    h.events.release(idle).unwrap();
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

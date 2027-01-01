use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;

#[test]
fn referenced_storage_refusal_precedes_child_creation_and_inheritance_reuses_storage() {
    let mut h = Harness::new(32);
    let parameter = AudioEventParameterInfo {
        name: "gain".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.5,
        },
        flags: AudioEventParameterFlags::empty(),
    };
    let mut parent = definition(Instrument::Nested {
        event: "child".into(),
        parameters: Default::default(),
        inherit_bus: true,
        inherit_parameters: true,
    });
    parent.parameters.push(parameter.clone());
    let parent = h.events.create(Arc::new(parent)).unwrap();
    h.events.set_parameter(parent, "gain", 0.75).unwrap();
    let mut source = h.events.instances.remove(&parent).unwrap();
    h.events.updating = 1;
    let mut child = definition(Instrument::Programmer { name: "pending".into() });
    child.parameters.push(parameter);
    let child = Arc::new(child);
    let reference = "child".repeat(1024);
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let next = h.events.next_id;
    for category in [Some(AudioMemoryCategory::Dsp), None] {
        memory
            .set_limit(category, memory.usage(category).reserved_bytes + 1024)
            .unwrap();
        assert!(matches!(
            h.events
                .start_referenced(&source, Arc::clone(&child), &reference, &Default::default(), None),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        assert_eq!(h.events.next_id, next);
        assert!(h.events.instances.is_empty());
        assert!(h.receiver.is_empty());
        memory.set_limit(category, u64::MAX).unwrap();
    }
    let child = h
        .events
        .start_referenced(&source, child, &reference, &Default::default(), None)
        .unwrap();
    assert_eq!(child.raw(), next);
    assert_eq!(h.events.instance(child).unwrap().asset_reference(), reference);
    assert_eq!(h.events.instance(child).unwrap().bus(), source.bus());
    assert_eq!(h.events.parameter(child, "gain"), Some(0.75));
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > baseline + reference.len() as u64);
    memory
        .set_limit(
            Some(AudioMemoryCategory::Dsp),
            memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        )
        .unwrap();
    let instance = h.events.instances.get_mut(&child).unwrap();
    assert!(Arc::ptr_eq(&instance.nested.ancestors[0], &source.definition));
    for enabled in [false, true, false, true] {
        source.nested.inherit_parameters = enabled;
        crate::event::nested::parameters::apply(&source, instance);
        assert_eq!(instance.local_parameter(0), if enabled { 0.75 } else { 0.5 });
        assert_eq!(memory.usage(None).reserved_bytes, retained);
    }
    drop(source);
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn nested_retirement_uses_capacity_admitted_before_start() {
    let mut h = Harness::new(32);
    let child = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&child);
    acacia_loader::engine::handle_set_loaded(
        &child,
        acacia_audio_event_model::AudioEvent::from(definition(Instrument::Programmer { name: "pending".into() })),
    );
    h.definitions.insert("child".into(), child);
    let parent = h
        .events
        .create(Arc::new(definition(Instrument::Nested {
            event: "child".into(),
            parameters: Default::default(),
            inherit_parameters: false,
            inherit_bus: false,
        })))
        .unwrap();
    h.events.start(parent, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(parent).unwrap().unwrap();
    let memory = h.audio.memory();
    let usage = memory.usage(None);
    memory.set_limit(None, usage.reserved_bytes).unwrap();
    h.events.stop(parent, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    assert_eq!(h.events.state(parent), EventState::Stopped);
    assert!(h.events.instance(child).is_none());
    assert!(h.events.retired_definitions.contains_key(&child));
    assert_eq!(memory.usage(None).rejected_allocations, usage.rejected_allocations);
    h.tick();
    assert!(h.events.retired_definitions.is_empty());
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn full_marker_backlogs_retain_only_referenced_children_without_update_allocation() {
    let mut h = Harness::new(32);
    let child = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&child);
    let mut data = definition(Instrument::Programmer { name: "pending".into() });
    data.timeline.markers.push(acacia_audio_event_model::Marker {
        name: "retained".into(),
        position_seconds: 0.0,
    });
    acacia_loader::engine::handle_set_loaded(&child, acacia_audio_event_model::AudioEvent::from(data));
    h.definitions.insert("child".into(), child);
    let parents: Vec<_> = (0..3)
        .map(|_| {
            let id = h
                .events
                .create(Arc::new(definition(Instrument::Nested {
                    event: "child".into(),
                    parameters: Default::default(),
                    inherit_parameters: false,
                    inherit_bus: false,
                })))
                .unwrap();
            h.events.start(id, Quantization::Immediate).unwrap();
            id
        })
        .collect();
    h.tick();
    let children: Vec<_> = parents.iter().map(|id| h.events.child(*id).unwrap().unwrap()).collect();
    for id in parents {
        h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    }
    h.tick();
    for id in &children {
        assert!(h.events.retired_definitions.contains_key(id));
    }
    let memory = h.audio.memory();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    for index in 0..acacia_audio_clock::clock::scheduling::MAX_PENDING_NOTICES {
        h.events.notices.push(PendingNotice::Marker(AudioMarkerNotice {
            event: children[if index % 2 == 0 { 2 } else { 0 }],
            index: 0,
            dsp_sample: 0,
        }));
    }
    let measured = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(measured.allocations, 0);
    assert_eq!(measured.deallocations, 0);
    assert!(!h.events.retired_definitions.contains_key(&children[1]));
    #[cfg(feature = "script-bridge")]
    {
        assert_eq!(h.events.marker(children[0], 0).unwrap().name, "retained");
        assert_eq!(h.events.marker(children[2], 0).unwrap().name, "retained");
    }
    let released_names = h
        .events
        .drain_notices()
        .map(|notice| match notice {
            PendingNotice::ConcurrencyDecision(decision) => decision.name.capacity() as u64,
            _ => 0,
        })
        .sum::<u64>();
    h.tick();
    assert!(h.events.retired_definitions.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, retained - released_names);
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn a_referenced_child_starts_from_its_source_s_combined_volume_and_rate() {
    let mut h = Harness::new(8);
    let parent = definition(Instrument::Nested {
        event: "child".into(),
        parameters: Default::default(),
        inherit_bus: false,
        inherit_parameters: false,
    });
    let parent = h.events.create(Arc::new(parent)).unwrap();
    h.events.set_volume(parent, 0.5).unwrap();
    h.events.set_playback_rate(parent, 1.5).unwrap();
    let mut source = h.events.instances.remove(&parent).unwrap();
    source.inherited.volume = 0.5;
    source.inherited.playback_rate = 2.0;
    h.events.updating = 1;
    let child = Arc::new(definition(Instrument::Programmer { name: "pending".into() }));

    let child = h
        .events
        .start_referenced(&source, child, "child", &Default::default(), None)
        .unwrap();

    let inherited = &h.events.instance(child).unwrap().inherited;
    assert_eq!((inherited.volume, inherited.playback_rate), (0.25, 3.0));
}

use super::*;

#[test]
fn referenced_storage_refusal_precedes_child_creation_and_inheritance_reuses_storage() {
    let mut h = Harness::new(32);
    let parameter = ParameterDefinition {
        name: "gain".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.5,
        },
        flags: ParameterFlags::empty(),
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
    let mut child = definition(Instrument::Programmer {
        name: "pending".into(),
    });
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
            h.events.start_referenced(
                &source,
                Arc::clone(&child),
                &reference,
                &Default::default(),
                None
            ),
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
    assert_eq!(child.0, next);
    assert_eq!(
        h.events.instance(child).unwrap().asset_reference(),
        reference
    );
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
    assert!(Arc::ptr_eq(
        &instance.nested.ancestors[0],
        &source.definition
    ));
    for enabled in [false, true, false, true] {
        source.nested.inherit_parameters = enabled;
        crate::event::nested::parameters::apply(&source, instance);
        assert_eq!(
            instance.local_parameter(0),
            if enabled { 0.75 } else { 0.5 }
        );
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
    child.set_loading();
    child.set_loaded(definition(Instrument::Programmer {
        name: "pending".into(),
    }));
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
    h.events.stop(parent, Fade::NONE).unwrap();
    h.tick();
    assert_eq!(h.events.state(parent), EventState::Stopped);
    assert!(h.events.instance(child).is_none());
    assert!(h.events.retired_definitions.contains_key(&child));
    assert_eq!(
        memory.usage(None).rejected_allocations,
        usage.rejected_allocations
    );
    h.tick();
    assert!(h.events.retired_definitions.is_empty());
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

use super::*;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_get_inherit_parameters;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_set_inherit_parameters;
use acacia_audio_device::AudioEventDefinition;
use acacia_audio_device::Instrument;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;

fn continuous(name: &str, default: f32) -> ParameterDefinition {
    ParameterDefinition {
        name: name.into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default,
        },
        flags: ParameterFlags::empty(),
    }
}

fn labeled(labels: &[&str]) -> ParameterDefinition {
    ParameterDefinition {
        name: "mode".into(),
        kind: ParameterKind::Labeled {
            labels: labels.iter().map(|label| (*label).into()).collect(),
            default: 0,
        },
        flags: ParameterFlags::empty(),
    }
}

fn parent(parameters: Vec<ParameterDefinition>) -> AudioEventDefinition {
    let mut definition = reference("root", "leaf");
    let Instrument::Nested {
        inherit_parameters, ..
    } = &mut definition.instrument
    else {
        unreachable!()
    };
    *inherit_parameters = true;
    definition.parameters = parameters;
    definition
}

fn leaf(parameters: Vec<ParameterDefinition>) -> AudioEventDefinition {
    let mut definition = definition(Instrument::Single {
        clip: "tone".into(),
    });
    definition.parameters = parameters;
    definition
}

#[test]
fn nested_parameter_inheritance_drives_audio_and_restores_child_base() {
    let mut h = Harness::new(32);
    h.clip("tone", 96_000);
    let mut child_definition = leaf(vec![continuous("gain", 1.0)]);
    child_definition.automation.push(
        Automation::new(
            "gain",
            AutomationTarget::Volume,
            vec![(0.0, 0.0), (1.0, 1.0)],
        )
        .unwrap(),
    );
    asset(&mut h, "leaf", child_definition);
    let definition = parent(vec![continuous("gain", 0.75)]);
    assert_eq!(
        AudioEventDefinition::from_value(acacia_binary::to_value(&definition).unwrap()).unwrap(),
        definition
    );
    let root = begin(&mut h, definition);
    assert!(h.events.inherit_parameters(root).unwrap());
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    level(&h.render(16), 0.75);
    h.events.set_parameter(root, "gain", 0.5).unwrap();
    h.events.set_parameter(child, "gain", 0.2).unwrap();
    h.tick();
    assert_eq!(h.events.parameter(child, "gain"), Some(0.5));
    level(&h.render(16), 0.5);
    h.events.set_inherit_parameters(root, false).unwrap();
    h.tick();
    assert_eq!(h.events.parameter(child, "gain"), Some(0.2));
    level(&h.render(16), 0.2);
    h.events.pause(root).unwrap();
    h.events.set_inherit_parameters(root, true).unwrap();
    h.events.set_parameter(root, "gain", 0.25).unwrap();
    h.tick();
    level(&h.render(16), 0.0);
    h.events.resume(root).unwrap();
    h.events.set_timeline_position(root, 0.5).unwrap();
    h.tick();
    h.render(256); // Seek ramp.
    h.tick();
    level(&h.render(16), 0.25);
    h.events.stop(root, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    assert!(h.events.instance(child).is_none());
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    assert!(h.events.inherit_parameters(root).unwrap());
    assert_ne!(h.events.child(root).unwrap().unwrap(), child);
    level(&h.render(16), 0.75); // Parent's ordinary stop reset still applies.
}

#[test]
fn nested_parameter_inheritance_maps_labels_clamps_ranges_and_skips_shared_or_read_only() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let mut shared = continuous("shared", 0.2);
    shared.flags = ParameterFlags::GLOBAL;
    let mut read_only = continuous("fixed", 0.3);
    read_only.flags = ParameterFlags::READ_ONLY;
    let mut range = continuous("range", 0.2);
    range.kind = ParameterKind::Continuous {
        min: 0.1,
        max: 0.4,
        default: 0.2,
    };
    let mut discrete = continuous("step", 0.0);
    discrete.kind = ParameterKind::Discrete {
        min: 0,
        max: 2,
        default: 0,
    };
    asset(
        &mut h,
        "leaf",
        leaf(vec![
            labeled(&["loud", "quiet", "extra"]),
            range,
            discrete.clone(),
            shared.clone(),
            read_only,
            continuous("parent_global", 0.3),
            continuous("only_child", 0.4),
            continuous("readonly_parent", 0.0),
        ]),
    );
    discrete.kind = ParameterKind::Discrete {
        min: 0,
        max: 8,
        default: 8,
    };
    let mut parent_global = continuous("parent_global", 0.8);
    parent_global.flags = ParameterFlags::GLOBAL;
    let mut readonly_parent = continuous("readonly_parent", 0.6);
    readonly_parent.flags = ParameterFlags::READ_ONLY;
    let root = begin(
        &mut h,
        parent(vec![
            labeled(&["quiet", "loud"]),
            continuous("range", 0.9),
            discrete,
            shared,
            continuous("fixed", 0.9),
            parent_global,
            readonly_parent,
        ]),
    );
    h.events.set_global_parameter("shared", 0.7).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.parameter_label(child, "mode"), Some("quiet"));
    for (name, value) in [
        ("range", 0.4),
        ("step", 2.0),
        ("shared", 0.7),
        ("fixed", 0.3),
        ("parent_global", 0.3),
        ("only_child", 0.4),
        ("readonly_parent", 0.6),
    ] {
        assert_eq!(h.events.parameter(child, name), Some(value), "{name}");
    }
    h.events.set_parameter_label(root, "mode", "loud").unwrap();
    h.events.set_parameter(root, "range", 0.0).unwrap();
    h.tick();
    assert_eq!(h.events.parameter_label(child, "mode"), Some("loud"));
    assert_eq!(h.events.parameter(child, "range"), Some(0.1));
}

#[test]
fn nested_parameter_overrides_win_and_inheritance_is_opt_in() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    asset(&mut h, "leaf", leaf(vec![continuous("mode", 0.4)]));
    let mut definition = parent(vec![labeled(&["quiet", "loud"])]);
    let Instrument::Nested { parameters, .. } = &mut definition.instrument else {
        unreachable!()
    };
    parameters.insert("mode".into(), 0.25);
    let root = begin(&mut h, definition);
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.parameter(child, "mode"), Some(0.25));
    h.events.set_parameter(child, "mode", 0.6).unwrap();
    h.events.set_parameter_label(root, "mode", "loud").unwrap();
    h.tick();
    assert_eq!(h.events.parameter(child, "mode"), Some(0.6));
    let mut independent = reference("independent", "leaf");
    independent.parameters.push(continuous("mode", 0.9));
    let serialized = toml::to_string(&independent)
        .unwrap()
        .replace("inherit_parameters = false\n", "");
    let independent = begin(&mut h, toml::from_str(&serialized).unwrap());
    h.tick();
    assert!(!h.events.inherit_parameters(independent).unwrap());
    let independent_child = h.events.child(independent).unwrap().unwrap();
    assert_eq!(h.events.parameter(independent_child, "mode"), Some(0.4));
}

#[test]
fn nested_parameter_inheritance_rejects_incompatible_children_atomically() {
    for child_parameter in [continuous("mode", 0.4), labeled(&["quiet"])] {
        let mut h = Harness::new(32);
        h.clip("tone", 48_000);
        asset(&mut h, "leaf", leaf(vec![child_parameter]));
        let definition = parent(vec![labeled(&["quiet", "loud"])]);
        let root = begin(&mut h, definition.clone());
        h.tick();
        h.tick();
        assert_eq!(h.events.state(root), EventState::Stopped);
        assert!(
            h.events
                .instance(root)
                .unwrap()
                .error()
                .unwrap()
                .contains("mode")
        );
        assert_eq!(h.events.instances.len(), 1);
        assert!(h.receiver.is_empty());
        let root = h.events.create(Arc::new(definition)).unwrap();
        h.events.set_inherit_parameters(root, false).unwrap();
        h.events.start(root, Quantization::Immediate).unwrap();
        h.tick();
        let child = h.events.child(root).unwrap().unwrap();
        let before = h.events.parameter(child, "mode");
        assert!(h.events.set_inherit_parameters(root, true).is_err());
        assert!(!h.events.inherit_parameters(root).unwrap());
        h.tick();
        assert_eq!(h.events.parameter(child, "mode"), before);
        assert!(h.events.set_inherit_parameters(child, true).is_err());
        assert!(h.events.inherit_parameters(child).is_err());
        h.events.release(root).unwrap();
        assert!(h.events.inherit_parameters(root).is_err());
        assert!(h.events.set_inherit_parameters(root, false).is_err());
        assert!(h.events.inherit_parameters(AudioEventId(u32::MAX)).is_err());
    }
}

#[test]
fn nested_parameter_inheritance_validates_after_pending_assets_load() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    h.definitions.insert("leaf".into(), handle.clone());
    let root = begin(&mut h, parent(vec![labeled(&["quiet", "loud"])]));
    h.tick();
    assert!(h.events.child(root).unwrap().is_none());
    handle.set_loaded(leaf(vec![continuous("mode", 0.5)]));
    h.tick();
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert!(h.receiver.is_empty());
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn nested_parameter_inheritance_crosses_three_levels_without_double_smoothing() {
    let mut h = Harness::new(32);
    h.clip("tone", 96_000);
    let mut parameter = continuous("gain", 0.0);
    parameter.flags = ParameterFlags::VELOCITY;
    asset(&mut h, "leaf", leaf(vec![parameter.clone()]));
    let mut middle = parent(vec![parameter.clone()]);
    middle.name = "middle".into();
    asset(&mut h, "middle", middle);
    let mut definition = parent(vec![parameter]);
    let Instrument::Nested { event, .. } = &mut definition.instrument else {
        unreachable!()
    };
    *event = "middle".into();
    let root = begin(&mut h, definition);
    h.events.set_parameter(root, "gain", 1.0).unwrap();
    h.tick();
    let middle = h.events.child(root).unwrap().unwrap();
    let child = h.events.child(middle).unwrap().unwrap();
    h.events
        .set_parameter_velocity(middle, "gain", 0.01)
        .unwrap();
    h.events
        .set_parameter_velocity(child, "gain", 0.01)
        .unwrap();
    h.events.set_parameter(child, "gain", 1.0).unwrap();
    h.render(4800);
    h.tick();
    // Nested updates sample before the child's progress refresh. No more
    // render time is needed to pass the newly smoothed parent value through.
    let expected = h.events.parameter(root, "gain").unwrap();
    assert!((expected - 0.1).abs() < 1e-6);
    h.tick();
    assert_eq!(h.events.parameter(middle, "gain"), Some(expected));
    assert_eq!(h.events.parameter(child, "gain"), Some(expected));
    h.events.set_inherit_parameters(middle, false).unwrap();
    h.tick();
    assert!((h.events.parameter(child, "gain").unwrap() - 0.001).abs() < 1e-6);
}

#[cfg(feature = "ffi")]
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
        assert_eq!(acacia_audio_event_get_inherit_parameters(root.0), 1);
        assert_eq!(
            acacia_audio_event_set_inherit_parameters(root.0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_get_inherit_parameters(root.0), 1);
        assert_eq!(acacia_audio_event_get_inherit_parameters(child.0), u8::MAX);
        assert_eq!(
            acacia_audio_event_set_inherit_parameters(child.0, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_set_inherit_parameters(root.0, 0),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_event_get_inherit_parameters(root.0), 0);
    })
    .expect("no world is bound");
    h.events = world.remove_resource::<AudioEvents>().unwrap();
    h.tick();
    assert_eq!(h.events.parameter(child, "gain"), Some(0.2));
}

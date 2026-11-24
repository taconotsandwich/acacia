use super::*;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_get_bus;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_get_inherit_bus;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_set_inherit_bus;
use acacia_audio_core::BusId;
use acacia_audio_device::AudioEventDefinition;
use acacia_audio_device::EventLayer;
use acacia_audio_device::Instrument;
use acacia_audio_device::mixer::control::routing::AudioMixerInternal as _;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::config::BusConfig;
use acacia_audio_mixer::config::SendTap;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;

fn harness() -> Harness {
    let config = AudioConfig {
        buses: vec![
            BusConfig {
                name: "Parent".into(),
                id: Some(1),
                volume_db: -6.020_6,
                effects: vec![DspEffectConfig::Gain { gain_db: 0.0 }],
                ..Default::default()
            },
            BusConfig {
                name: "Child".into(),
                id: Some(2),
                volume_db: -12.041_2,
                effects: vec![DspEffectConfig::Gain { gain_db: 0.0 }],
                ..Default::default()
            },
            BusConfig {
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
    let mut leaf = definition(Instrument::Single {
        clip: "tone".into(),
    });
    leaf.bus = "Child".into();
    leaf
}

#[test]
fn nested_bus_inheritance_routes_audio_and_changes_only_between_starts() {
    let mut h = harness();
    let mut definition = leaf();
    definition
        .effects
        .push(DspEffectConfig::Gain { gain_db: -6.020_6 }.into());
    asset(&mut h, "leaf", definition);
    let definition = parent("leaf");
    assert_eq!(
        toml::from_str::<AudioEventDefinition>(&toml::to_string(&definition).unwrap()).unwrap(),
        definition
    );
    let root = begin(&mut h, definition);
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.instance(child).unwrap().bus(), "Parent");
    assert_eq!(h.events.instance(child).unwrap().definition().bus, "Child");
    assert!(h.events.inherit_bus(root).unwrap());
    assert!(h.events.set_inherit_bus(root, false).is_err());
    assert!(h.events.inherit_bus(root).unwrap());
    assert!(h.events.inherit_bus(child).is_err());
    assert!(h.events.set_inherit_bus(child, true).is_err());
    level(&h.render(16), 0.25); // Inherited 0.5 bus times child's own 0.5 insert.
    h.events.stop(root, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    h.events.set_inherit_bus(root, false).unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.instance(child).unwrap().bus(), "Child");
    level(&h.render(16), 0.125);
    h.events.release(root).unwrap();
    assert!(h.events.inherit_bus(root).is_err());
    assert!(h.events.set_inherit_bus(root, true).is_err());
    assert!(h.events.inherit_bus(AudioEventId(u32::MAX)).is_err());
}

#[test]
fn nested_bus_inheritance_respects_each_level_override() {
    for root_inherits in [false, true] {
        for middle_inherits in [false, true] {
            let mut h = harness();
            let mut child = leaf();
            child.bus = "Master".into();
            asset(&mut h, "leaf", child);
            let mut middle = parent("leaf");
            middle.name = "middle".into();
            middle.bus = "Child".into();
            let Instrument::Nested { inherit_bus, .. } = &mut middle.instrument else {
                unreachable!()
            };
            *inherit_bus = middle_inherits;
            asset(&mut h, "middle", middle);
            let root = h.events.create(Arc::new(parent("middle"))).unwrap();
            h.events.set_inherit_bus(root, root_inherits).unwrap();
            h.events.start(root, Quantization::Immediate).unwrap();
            h.tick();
            let middle = h.events.child(root).unwrap().unwrap();
            let child = h.events.child(middle).unwrap().unwrap();
            let middle_bus = if root_inherits { "Parent" } else { "Child" };
            assert_eq!(h.events.instance(middle).unwrap().bus(), middle_bus);
            let (bus, gain) = if !middle_inherits {
                ("Master", 1.0)
            } else if root_inherits {
                ("Parent", 0.5)
            } else {
                ("Child", 0.25)
            };
            assert_eq!(h.events.instance(child).unwrap().bus(), bus);
            level(&h.render(16), gain);
        }
    }
}

#[test]
fn nested_bus_inheritance_keeps_layer_pause_and_seek_on_the_selected_route() {
    let mut h = harness();
    let mut child = leaf();
    child.instrument = Instrument::Layered {
        layers: vec![
            EventLayer {
                clip: "tone".into(),
                volume: 0.5,
                playback_rate: 1.0,
                ..Default::default()
            },
            EventLayer {
                clip: "tone".into(),
                volume: 0.5,
                playback_rate: 1.0,
                ..Default::default()
            },
        ],
    };
    asset(&mut h, "leaf", child);
    let root = begin(&mut h, parent("leaf"));
    h.tick();
    level(&h.render(480), 0.5);
    h.tick();
    let before = h.events.timeline_position(root);
    assert!((before - 0.01).abs() < 1e-6);
    h.mixer.set_bus_paused(BusId(1), true).unwrap();
    level(&h.render(480), 0.0);
    h.tick();
    assert_eq!(h.events.timeline_position(root), before);
    h.mixer.set_bus_paused(BusId(1), false).unwrap();
    h.render(16);
    h.tick();
    h.events.set_timeline_position(root, 0.5).unwrap();
    h.tick();
    h.render(256);
    h.tick();
    level(&h.render(16), 0.5);
    assert!(h.events.timeline_position(root) >= 0.5);
}

#[test]
fn nested_bus_inheritance_applies_effect_and_send_automation_to_the_effective_bus() {
    let mut h = harness();
    let mut child = leaf();
    child.parameters.push(ParameterDefinition {
        name: "level".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 1.0,
        },
        flags: ParameterFlags::empty(),
    });
    child.automation = vec![
        Automation::new(
            "level",
            AutomationTarget::EffectParam { slot: 0, index: 0 },
            vec![(0.0, 0.0), (1.0, -6.020_6)],
        )
        .unwrap(),
        Automation::new(
            "level",
            AutomationTarget::SendLevel {
                target_bus: "Return".into(),
            },
            vec![(0.0, 0.0), (1.0, 0.5)],
        )
        .unwrap(),
    ];
    asset(&mut h, "leaf", child);
    let root = begin(&mut h, parent("leaf"));
    h.tick();
    assert_eq!(
        h.mixer.get_send(BusId(1), BusId(3)),
        Some((0.5, SendTap::PostFader))
    );
    assert!(h.mixer.get_send(BusId(2), BusId(3)).is_none());
    level(&h.render(16), 0.375); // 0.5 effect * 0.5 parent bus * (dry + 0.5 return).
    let child = h.events.child(root).unwrap().unwrap();
    h.events.set_parameter(child, "level", 0.0).unwrap();
    h.tick();
    level(&h.render(16), 0.5);
}

#[test]
fn nested_bus_inheritance_reports_missing_routes_before_voice_admission() {
    let mut h = harness();
    asset(&mut h, "leaf", leaf());
    let mut definition = parent("leaf");
    definition.bus = "missing".into();
    let root = begin(&mut h, definition);
    h.tick();
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert!(
        h.events
            .instance(root)
            .unwrap()
            .error()
            .unwrap()
            .contains("missing")
    );
    assert_eq!(h.events.instances.len(), 1);
    assert!(h.receiver.is_empty());
}

#[cfg(feature = "ffi")]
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
        assert_eq!(acacia_audio_event_get_inherit_bus(root.0), 1);
        assert_eq!(
            acacia_audio_event_set_inherit_bus(root.0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_set_inherit_bus(root.0, 0),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_event_get_inherit_bus(root.0), 0);
        assert_eq!(
            acacia_audio_event_set_inherit_bus(root.0, 1),
            StatusCode::Ok
        );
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
            acacia_audio_event_set_inherit_bus(root.0, 0),
            StatusCode::InvalidArgument
        );
        let mut name = [0; 6];
        // SAFETY: `name` holds 6 writable bytes.
        let copied = unsafe { acacia_audio_event_get_bus(child.0, name.as_mut_ptr(), 6) };
        assert_eq!(copied, 6);
        assert_eq!(&name, b"Parent");
        // SAFETY: a null output with zero capacity only queries the length.
        let length = unsafe { acacia_audio_event_get_bus(child.0, std::ptr::null_mut(), 0) };
        assert_eq!(length, 6);
        assert_eq!(acacia_audio_event_get_inherit_bus(child.0), u8::MAX);
    })
    .expect("no world is bound");
}

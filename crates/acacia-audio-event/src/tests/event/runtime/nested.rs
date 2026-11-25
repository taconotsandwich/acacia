use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::SendTap;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::BusId;
use acacia_audio_device::AudioNotice;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::StealingMode;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;

#[path = "nested/children.rs"]
mod children;
#[path = "nested/parameters.rs"]
mod parameters;
#[path = "nested/routing.rs"]
mod routing;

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

fn level(output: &[f32], gain: f32) {
    let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * gain;
    assert!(
        output.iter().all(|value| (value - expected).abs() < 1e-5),
        "{output:?} != {expected}"
    );
}

#[test]
fn nested_controls_multiply_and_parent_owns_lifetime() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let child_definition = definition(Instrument::Single {
        clip: "tone".into(),
    });
    asset(&mut h, "child", child_definition);
    let root = begin(&mut h, reference("root", "child"));
    assert_eq!(h.events.child(root).unwrap(), None);
    h.events.set_volume(root, 0.5).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert!(h.events.release(child).is_err());
    assert!(h.events.start(child, Quantization::Immediate).is_err());
    level(&h.render(16), 0.5);
    h.events.set_volume(child, 0.25).unwrap();
    h.tick();
    level(&h.render(16), 0.125);
    h.events.set_volume(root, 0.25).unwrap();
    h.tick();
    level(&h.render(16), 0.0625);
    h.events.pause(root).unwrap();
    h.tick();
    level(&h.render(16), 0.0);
    h.events.pause(child).unwrap();
    h.events.resume(root).unwrap();
    h.tick();
    level(&h.render(16), 0.0);
    h.events.resume(child).unwrap();
    h.tick();
    level(&h.render(16), 0.0625);
    h.events.stop(root, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert!(h.events.instance(child).is_none());
    assert_eq!(h.events.child(root).unwrap(), None);
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let second = h.events.child(root).unwrap().unwrap();
    assert_ne!(child, second);
    level(&h.render(16), 0.25);
    h.events.release(root).unwrap();
    h.render(48_000);
    h.tick();
    assert!(h.events.instance(root).is_none());
    assert!(h.events.instance(second).is_none());
}

#[test]
fn nested_chain_resolves_in_one_update_and_reports_completion_together() {
    let mut h = Harness::new(8);
    h.clip("tone", 480);
    let leaf = definition(Instrument::Single {
        clip: "tone".into(),
    });
    asset(&mut h, "leaf", leaf);
    asset(&mut h, "middle", reference("middle", "leaf"));
    let root = begin(&mut h, reference("root", "middle"));
    h.tick();
    let middle = h.events.child(root).unwrap().unwrap();
    let leaf = h.events.child(middle).unwrap().unwrap();
    h.events.set_playback_rate(root, 2.0).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert_eq!(h.events.timeline_position(root), 0.01);
    assert!(h.events.instance(middle).is_none());
    assert!(h.events.instance(leaf).is_none());
    let stopped: Vec<_> = h
        .events
        .drain_notices()
        .filter_map(|notice| match notice {
            AudioNotice::EventStopped { event } => Some(event),
            _ => None,
        })
        .collect();
    assert_eq!(stopped, [leaf, middle, root]);
}

#[test]
fn nested_cycles_and_capacity_exhaustion_do_not_start_or_leak_voices() {
    for capacity in [2, 16] {
        let mut h = Harness::new(8);
        h.events = AudioEvents::new(&h.audio, capacity, 0).unwrap();
        asset(&mut h, "a", reference("a", "b"));
        asset(&mut h, "b", reference("b", "a"));
        let root = begin(&mut h, reference("root", "a"));
        for _ in 0..5 {
            h.tick();
        }
        assert_eq!(h.events.state(root), EventState::Stopped);
        assert!(h.events.instance(root).unwrap().error().is_some());
        assert_eq!(h.events.instances.len(), 1);
        assert!(h.receiver.is_empty());
        assert_eq!(h.audio.voice_pool.virtual_count(), 0);
    }
}

#[test]
fn pending_child_loading_can_be_cancelled_without_retained_descendants() {
    let mut h = Harness::new(1);
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    h.definitions.insert("waiting".into(), handle);
    let root = begin(&mut h, reference("root", "waiting"));
    h.tick();
    assert!(h.events.child(root).unwrap().is_none());
    h.events.stop(root, Fade::NONE).unwrap();
    h.events.release(root).unwrap();
    h.tick();
    assert!(h.events.instances.is_empty());
    assert!(h.receiver.is_empty());
}

#[test]
fn nested_assets_roundtrip_override_local_parameters_and_keep_child_presets() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let mut leaf = definition(Instrument::Single {
        clip: "tone".into(),
    });
    leaf.parameters.push(ParameterDefinition {
        name: "gain".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 1.0,
        },
        flags: ParameterFlags::empty(),
    });
    leaf.effects
        .push(DspEffectConfig::Gain { gain_db: -6.0 }.into());
    asset(&mut h, "leaf", leaf);
    let mut definition = reference("root", "leaf");
    let Instrument::Nested { parameters, .. } = &mut definition.instrument else {
        unreachable!()
    };
    parameters.insert("gain".into(), 0.25);
    assert_eq!(
        toml::from_str::<AudioEventDefinition>(&toml::to_string(&definition).unwrap()).unwrap(),
        definition
    );
    assert_eq!(
        AudioEventDefinition::from_value(acacia_binary::to_value(&definition).unwrap()).unwrap(),
        definition
    );
    assert_eq!(definition.asset_references_mut()[0].as_str(), "leaf");
    let root = begin(&mut h, definition);
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.parameter(child, "gain"), Some(0.25));
    level(&h.render(8), 10.0_f32.powf(-6.0 / 20.0));
    assert!(
        h.events
            .set_send(root, BusId(0), 1.0, SendTap::PostFader)
            .is_err()
    );
    assert!(h.events.set_modulator(root, 0, None).is_err());
    h.events.set_effect_bypass(child, 0, true).unwrap();
    h.tick();
    level(&h.render(8), 1.0);
    h.events.set_timeline_position(root, 0.5).unwrap();
    h.tick();
    h.render(192);
    h.tick();
    assert!(h.events.timeline_position(root) >= 0.5);
    assert_eq!(
        h.events.timeline_position(root),
        h.events.timeline_position(child)
    );
}

#[test]
fn nested_parameter_failure_stops_before_a_leaf_can_start() {
    let mut h = Harness::new(8);
    h.clip("tone", 100);
    asset(
        &mut h,
        "leaf",
        definition(Instrument::Single {
            clip: "tone".into(),
        }),
    );
    let mut definition = reference("root", "leaf");
    let Instrument::Nested { parameters, .. } = &mut definition.instrument else {
        unreachable!()
    };
    parameters.insert("missing".into(), 1.0);
    let root = begin(&mut h, definition);
    h.tick();
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert!(h.events.instance(root).unwrap().error().is_some());
    assert_eq!(h.events.instances.len(), 1);
    assert!(h.receiver.is_empty());
}

#[test]
fn nested_programmer_request_names_the_owned_child() {
    let mut h = Harness::new(8);
    h.clip("tone", 480);
    asset(
        &mut h,
        "dialogue",
        definition(Instrument::Programmer {
            name: "speech".into(),
        }),
    );
    let root = begin(&mut h, reference("root", "dialogue"));
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(
        h.events.instance(child).unwrap().asset_reference(),
        "dialogue"
    );
    assert!(h.events.drain_notices().any(
        |notice| matches!(notice, AudioNotice::ProgrammerRequest { event, .. } if event == child)
    ));
    h.events
        .set_programmer_clip(child, &h.clips["tone"].get().unwrap())
        .unwrap();
    h.tick();
    level(&h.render(8), 1.0);
}

#[test]
fn nesting_depth_accepts_sixteen_instances_and_rejects_the_seventeenth() {
    for count in [15, 16] {
        let mut h = Harness::new(8);
        h.clip("tone", 1000);
        for index in 0..count {
            let mut event = if index == count - 1 {
                definition(Instrument::Single {
                    clip: "tone".into(),
                })
            } else {
                reference("", &(index + 1).to_string())
            };
            event.name = index.to_string();
            asset(&mut h, &index.to_string(), event);
        }
        let root = begin(&mut h, reference("root", "0"));
        h.tick();
        if count == 15 {
            assert_eq!(h.events.instances.len(), 16);
            level(&h.render(8), 1.0);
        } else {
            h.tick();
            assert_eq!(h.events.state(root), EventState::Stopped);
            assert!(h.events.instance(root).unwrap().error().is_some());
            assert_eq!(h.events.instances.len(), 1);
            assert!(h.receiver.is_empty());
        }
    }
}

#[test]
fn rejected_child_concurrency_does_not_stop_an_existing_owner() {
    let mut h = Harness::new(8);
    h.clip("tone", 1000);
    let mut leaf = definition(Instrument::Single {
        clip: "tone".into(),
    });
    leaf.max_instances = 1;
    leaf.stealing = StealingMode::None;
    asset(&mut h, "leaf", leaf);
    let first = begin(&mut h, reference("root", "leaf"));
    h.tick();
    level(&h.render(8), 1.0);
    let second = begin(&mut h, reference("root", "leaf"));
    h.tick();
    h.tick();
    assert_eq!(h.events.state(second), EventState::Stopped);
    assert_eq!(h.events.state(first), EventState::Playing);
    assert_eq!(h.events.instances.len(), 3);
    level(&h.render(8), 1.0);
}

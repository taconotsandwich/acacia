use super::*;

fn surface() -> ParameterDefinition {
    ParameterDefinition {
        name: "surface".into(),
        kind: ParameterKind::Labeled {
            labels: vec![
                "grass".into(),
                "stone".into(),
                "water".into(),
                "sand".into(),
            ],
            default: 0,
        },
        flags: ParameterFlags::empty(),
    }
}

fn container() -> SwitchContainer {
    SwitchContainer {
        parameter: "surface".into(),
        cases: vec![
            SwitchCase {
                label: "grass".into(),
                event: "grass".into(),
            },
            SwitchCase {
                label: "stone".into(),
                event: "stone".into(),
            },
        ],
        default_event: None,
        crossfade: fade(),
        child: Default::default(),
    }
}

fn switching(switch: SwitchContainer) -> AudioEventDefinition {
    let mut event = definition(Instrument::Switch(switch));
    event.name = "footsteps".into();
    event.parameters = vec![surface()];
    event
}

fn harness() -> Harness {
    let mut h = Harness::new(256);
    leaf(&mut h, "grass", 0.5);
    leaf(&mut h, "stone", 0.25);
    h
}

fn reference_of(h: &Harness, root: AudioEventId) -> String {
    let child = h.events.child(root).unwrap().expect("a current child");
    h.events.instance(child).unwrap().asset_reference().into()
}

fn retiring(h: &Harness, root: AudioEventId) -> Vec<AudioEventId> {
    h.events
        .instances
        .get(&root)
        .unwrap()
        .nested
        .children
        .retiring[..]
        .to_vec()
}

fn select(h: &mut Harness, root: AudioEventId, label: &str) {
    h.events
        .set_parameter_label(root, "surface", label)
        .unwrap();
}

/// A switch playing grass, past the start of its first block.
fn playing(h: &mut Harness) -> (AudioEventId, AudioEventId) {
    let root = begin(h, switching(container()));
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    level(&h.render(64), 0.5);
    h.tick();
    (root, child)
}

/// Render a mid-play reselect in blocks of `block` frames. Each block of game
/// time ticks once, as a frame would.
fn crossfade(block: usize) -> Vec<f32> {
    let mut h = harness();
    let (root, _) = playing(&mut h);
    select(&mut h, root, "stone");
    h.tick();
    let mut output = Vec::new();
    while output.len() < FADE_FRAMES * 2 {
        output.extend(h.render(block));
        h.tick();
    }
    output.truncate(FADE_FRAMES * 2);
    output
}

#[test]
fn the_label_selects_the_child() {
    let mut h = harness();
    let root = begin(&mut h, switching(container()));
    assert_eq!(h.events.child(root).unwrap(), None);
    h.tick();
    assert_eq!(reference_of(&h, root), "grass");
    level(&h.render(16), 0.5);

    let mut h = harness();
    let id = h.events.create(Arc::new(switching(container()))).unwrap();
    h.events
        .set_parameter_label(id, "surface", "stone")
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(reference_of(&h, id), "stone");
    level(&h.render(16), 0.25);
}

#[test]
fn a_label_without_a_case_plays_the_default() {
    let mut h = harness();
    leaf(&mut h, "fallback", 0.125);
    let mut switch = container();
    switch.default_event = Some("fallback".into());
    let id = h.events.create(Arc::new(switching(switch))).unwrap();
    h.events
        .set_parameter_label(id, "surface", "water")
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(reference_of(&h, id), "fallback");
    level(&h.render(16), 0.125);
    select(&mut h, id, "grass");
    h.tick();
    assert_eq!(reference_of(&h, id), "grass");
}

#[test]
fn a_reselect_crossfades_old_and_new_child_on_one_timeline() {
    let output = crossfade(64);
    for (frame, sample) in output.chunks(2).enumerate() {
        let progress = frame as f32 / FADE_FRAMES as f32;
        let expected = gain(0.5) * (1.0 - progress) + gain(0.25) * progress;
        assert!(
            (sample[0] - expected).abs() < 2e-3,
            "frame {frame}: {} != {expected}",
            sample[0]
        );
    }
    // Equal levels through a linear crossfade sum to a constant.
    let mut h = harness();
    leaf(&mut h, "stone", 0.5);
    let (root, _) = playing(&mut h);
    select(&mut h, root, "stone");
    h.tick();
    let flat = h.render(FADE_FRAMES);
    assert!(
        flat.iter().all(|value| (value - gain(0.5)).abs() < 2e-3),
        "a linear crossfade of equal levels must not dip"
    );
}

#[test]
fn the_crossfade_does_not_depend_on_block_size() {
    let reference = crossfade(64);
    for block in [32, 128, 480, 1_024] {
        let other = crossfade(block);
        assert_eq!(other.len(), reference.len());
        for (index, (a, b)) in reference.iter().zip(&other).enumerate() {
            assert!(
                (a - b).abs() < 1e-4,
                "block {block}, sample {index}: {a} != {b}"
            );
        }
    }
}

#[test]
fn a_reselect_retires_the_old_child_through_the_child_set() {
    let mut h = harness();
    let (root, old) = playing(&mut h);
    select(&mut h, root, "stone");
    h.tick();
    let new = h.events.child(root).unwrap().unwrap();
    assert_ne!(new, old);
    assert_eq!(retiring(&h, root), [old]);
    assert_eq!(h.events.state(old), EventState::Stopping);
    assert_eq!(h.events.state(new), EventState::Playing);
    assert_eq!(h.events.state(root), EventState::Playing);

    h.render(FADE_FRAMES);
    h.tick();
    h.render(1);
    h.tick();
    assert!(h.events.instance(old).is_none());
    assert!(retiring(&h, root).is_empty());
    assert_eq!(h.events.child(root).unwrap(), Some(new));
    assert_eq!(h.events.state(root), EventState::Playing);
    level(&h.render(16), 0.25);
}

#[test]
fn a_reselect_starts_now_and_takes_the_parents_controls_at_once() {
    let mut h = harness();
    let (root, _) = playing(&mut h);
    h.render(4_800);
    h.tick();
    h.events.set_volume(root, 0.5).unwrap();
    select(&mut h, root, "stone");
    h.tick();
    let new = h.events.child(root).unwrap().unwrap();
    let start = h.events.instance(new).unwrap().start_at.clone().unwrap();
    assert_eq!(start.dsp_sample(), 64 + 4_800);
    h.render(FADE_FRAMES);
    h.tick();
    h.render(1);
    h.tick();
    level(&h.render(16), 0.125);
}

#[test]
fn a_quantized_start_does_not_quantize_later_reselects() {
    let mut h = harness();
    h.beat.set_bpm(120.0).unwrap();
    h.render(64);
    let id = h.events.create(Arc::new(switching(container()))).unwrap();
    h.events.start(id, Quantization::NextBeat).unwrap();
    h.tick();
    let first = h.events.child(id).unwrap().unwrap();
    let quantized = h.events.instance(first).unwrap().start_at.clone().unwrap();
    assert!(quantized.dsp_sample() > 128, "{}", quantized.dsp_sample());
    h.render(64);
    h.tick();
    select(&mut h, id, "stone");
    h.tick();
    let second = h.events.child(id).unwrap().unwrap();
    assert_ne!(second, first);
    let start = h.events.instance(second).unwrap().start_at.clone().unwrap();
    assert_eq!(start.dsp_sample(), 128);
}

#[test]
fn at_capacity_the_current_child_survives_and_the_switch_catches_up() {
    let mut h = harness();
    let (root, child) = playing(&mut h);
    let capacity = h.events.capacity;
    h.events.capacity = h.events.instances.len();

    select(&mut h, root, "stone");
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), Some(child));
    assert_eq!(h.events.state(child), EventState::Playing);
    assert_eq!(h.events.state(root), EventState::Playing);
    assert!(retiring(&h, root).is_empty());
    let error = h.events.instance(root).unwrap().error().unwrap();
    assert!(error.contains("capacity"), "{error}");
    level(&h.render(64), 0.5);
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), Some(child));
    level(&h.render(64), 0.5);

    h.events.capacity = capacity;
    h.tick();
    assert_ne!(h.events.child(root).unwrap(), Some(child));
    assert_eq!(reference_of(&h, root), "stone");
    assert_eq!(h.events.instance(root).unwrap().error(), None);
    assert_eq!(retiring(&h, root), [child]);
}

#[test]
fn an_unavailable_event_keeps_the_current_child() {
    let mut h = harness();
    let mut switch = container();
    switch.cases[1].event = "absent".into();
    let root = begin(&mut h, switching(switch));
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    h.render(64);
    h.tick();

    select(&mut h, root, "stone");
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), Some(child));
    assert_eq!(h.events.state(root), EventState::Playing);
    let error = h.events.instance(root).unwrap().error().unwrap();
    assert!(error.contains("absent"), "{error}");
    level(&h.render(64), 0.5);

    let failed: Handle<AudioEventDefinition> = Handle::new(AssetId::new());
    failed.set_loading();
    failed.set_failed(Arc::new(acacia_loader::AssetError::Deserialize(
        "broken asset".into(),
    )));
    h.definitions.insert("absent".into(), failed);
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), Some(child));
    assert!(
        h.events
            .instance(root)
            .unwrap()
            .error()
            .unwrap()
            .contains("broken asset")
    );
    level(&h.render(64), 0.5);

    select(&mut h, root, "grass");
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), Some(child));
    assert_eq!(h.events.instance(root).unwrap().error(), None);
}

#[test]
fn without_a_current_child_a_failure_stops_the_event() {
    let mut h = harness();
    let mut switch = container();
    switch.cases[0].event = "absent".into();
    let root = begin(&mut h, switching(switch));
    h.tick();
    let error = h.events.instance(root).unwrap().error().unwrap();
    assert!(error.contains("absent"), "{error}");
    assert_ne!(h.events.state(root), EventState::Playing);
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);
}

#[test]
fn a_cycle_found_on_reselect_keeps_the_current_child() {
    let mut h = harness();
    let mut switch = container();
    switch.cases[1].event = "footsteps".into();
    asset(&mut h, "footsteps", switching(switch));
    let looped = h.definitions["footsteps"].get().unwrap();
    let root = h.events.create(looped).unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    h.render(64);
    h.tick();
    select(&mut h, root, "stone");
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), Some(child));
    let error = h.events.instance(root).unwrap().error().unwrap();
    assert!(error.contains("cycle"), "{error}");
    level(&h.render(64), 0.5);
}

#[test]
fn the_label_moving_during_a_load_replaces_the_load() {
    let mut h = harness();
    let slow: Handle<AudioEventDefinition> = Handle::new(AssetId::new());
    slow.set_loading();
    h.definitions.insert("stone".into(), slow.clone());
    leaf(&mut h, "water", 0.125);
    let mut switch = container();
    switch.cases.push(SwitchCase {
        label: "water".into(),
        event: "water".into(),
    });
    let root = begin(&mut h, switching(switch));
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    h.render(64);
    h.tick();

    select(&mut h, root, "stone");
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), Some(child));
    assert!(retiring(&h, root).is_empty());
    level(&h.render(64), 0.5);

    select(&mut h, root, "water");
    h.tick();
    assert_eq!(reference_of(&h, root), "water");
    assert_eq!(retiring(&h, root), [child]);

    // The abandoned load finishing changes nothing.
    slow.set_loaded(definition(Instrument::Single {
        clip: "stone".into(),
    }));
    h.tick();
    assert_eq!(reference_of(&h, root), "water");
    assert_eq!(retiring(&h, root), [child]);
}

#[test]
fn the_label_returning_during_a_load_keeps_the_child() {
    let mut h = harness();
    let slow: Handle<AudioEventDefinition> = Handle::new(AssetId::new());
    slow.set_loading();
    h.definitions.insert("stone".into(), slow.clone());
    let (root, child) = playing(&mut h);
    select(&mut h, root, "stone");
    h.tick();
    select(&mut h, root, "grass");
    h.tick();
    slow.set_loaded(definition(Instrument::Single {
        clip: "stone".into(),
    }));
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), Some(child));
    assert!(retiring(&h, root).is_empty());
    level(&h.render(64), 0.5);
}

#[test]
fn labels_naming_one_event_leave_it_playing() {
    let mut h = harness();
    let mut switch = container();
    switch.cases[1].event = "grass".into();
    switch.default_event = Some("grass".into());
    let root = begin(&mut h, switching(switch));
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    for label in ["stone", "water", "grass"] {
        select(&mut h, root, label);
        h.tick();
        assert_eq!(h.events.child(root).unwrap(), Some(child), "{label}");
        assert!(retiring(&h, root).is_empty());
        level(&h.render(16), 0.5);
    }
}

#[test]
fn no_case_and_no_default_is_silence_rather_than_an_error() {
    let mut h = harness();
    let id = h.events.create(Arc::new(switching(container()))).unwrap();
    h.events
        .set_parameter_label(id, "surface", "water")
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instance(id).unwrap().error(), None);
    level(&h.render(16), 0.0);

    let (root, child) = playing(&mut h);
    select(&mut h, root, "water");
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), None);
    assert_eq!(retiring(&h, root), [child]);
    assert_eq!(h.events.state(root), EventState::Stopping);
    assert_eq!(h.events.instance(root).unwrap().error(), None);
    let tail = h.render(FADE_FRAMES / 2);
    assert!(tail[0] > 0.0);
    h.render(FADE_FRAMES);
    h.tick();
    h.render(1);
    h.tick();
    assert!(h.events.instance(child).is_none());
    assert_eq!(h.events.state(root), EventState::Stopped);
}

#[test]
fn a_paused_or_keyed_off_event_holds_its_child() {
    let mut h = harness();
    let (root, child) = playing(&mut h);
    h.events.pause(root).unwrap();
    select(&mut h, root, "stone");
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), Some(child));
    assert!(retiring(&h, root).is_empty());
    h.events.resume(root).unwrap();
    h.tick();
    assert_ne!(h.events.child(root).unwrap(), Some(child));

    let mut h = harness();
    let (root, child) = playing(&mut h);
    h.events.key_off(root).unwrap();
    select(&mut h, root, "stone");
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), Some(child));
}

#[test]
fn a_paused_event_does_not_start_its_first_child() {
    let mut h = harness();
    let root = begin(&mut h, switching(container()));
    h.events.pause(root).unwrap();
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), None);
    assert_eq!(h.events.state(root), EventState::Playing);
    h.events.resume(root).unwrap();
    h.tick();
    assert_eq!(reference_of(&h, root), "grass");
}

#[test]
fn stopping_mid_crossfade_waits_for_the_retiring_child() {
    let mut h = harness();
    let (root, old) = playing(&mut h);
    select(&mut h, root, "stone");
    h.tick();
    let new = h.events.child(root).unwrap().unwrap();
    h.render(1);
    h.events.stop(root, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    h.render(1);
    h.tick();
    assert!(h.events.instance(new).is_none());
    assert_eq!(retiring(&h, root), [old]);
    assert_eq!(h.events.state(root), EventState::Stopping);
    h.render(FADE_FRAMES);
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);
}

#[test]
fn a_restart_selects_from_nothing() {
    let mut h = harness();
    let (root, _) = playing(&mut h);
    select(&mut h, root, "stone");
    h.tick();
    h.events.stop(root, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    h.render(FADE_FRAMES);
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);

    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(reference_of(&h, root), "grass");
    level(&h.render(16), 0.5);
}

#[test]
fn a_nested_child_takes_the_crossfade_at_its_leaf() {
    let mut h = harness();
    let mut wrapper = definition(Instrument::Nested {
        inherit_bus: false,
        inherit_parameters: false,
        event: "stone".into(),
        parameters: Default::default(),
    });
    wrapper.name = "wrapper".into();
    asset(&mut h, "wrapper", wrapper);
    let mut switch = container();
    switch.cases[1].event = "wrapper".into();
    let root = begin(&mut h, switching(switch));
    h.tick();
    h.render(64);
    h.tick();
    select(&mut h, root, "stone");
    h.tick();
    let output = h.render(FADE_FRAMES);
    let quarter = output[(FADE_FRAMES / 4) * 2];
    let expected = gain(0.5) * 0.75 + gain(0.25) * 0.25;
    assert!((quarter - expected).abs() < 2e-3, "{quarter} != {expected}");
}

#[test]
fn child_options_reach_each_selected_child() {
    let mut h = Harness::with_config(
        AudioConfig {
            buses: vec![BusConfig {
                name: "Footsteps".into(),
                id: Some(1),
                ..Default::default()
            }],
            ..Default::default()
        },
        256,
    );
    leaf(&mut h, "stone", 0.25);
    let mut stone = definition(Instrument::Single {
        clip: "stone".into(),
    });
    stone.parameters = vec![
        surface(),
        ParameterDefinition {
            name: "weight".into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 1.0,
                default: 0.0,
            },
            flags: ParameterFlags::empty(),
        },
    ];
    asset(&mut h, "stone", stone);
    let mut switch = container();
    switch.child.parameters = [("weight".to_string(), 0.75)].into_iter().collect();
    switch.child.inherit_parameters = true;
    switch.child.inherit_bus = true;
    switch.cases[0].event = "stone".into();
    let mut event = switching(switch);
    event.bus = "Footsteps".into();
    let root = begin(&mut h, event);
    select(&mut h, root, "stone");
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.parameter(child, "weight"), Some(0.75));
    assert_eq!(h.events.instance(child).unwrap().bus(), "Footsteps");
    assert_eq!(h.events.parameter_label(child, "surface"), Some("stone"));
}

#[test]
fn a_stable_label_costs_what_a_nested_parent_costs() {
    let mut nested = harness();
    let root = begin(
        &mut nested,
        definition(Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "grass".into(),
            parameters: Default::default(),
        }),
    );
    nested.tick();
    assert!(nested.events.child(root).unwrap().is_some());
    nested.render(64);
    nested.tick();
    nested.render(64);
    let idle =
        acacia_benchmark_support::counting_alloc::measure_memory_operations(|| nested.tick());

    let mut h = harness();
    let (root, child) = playing(&mut h);
    h.render(64);
    h.tick();
    h.render(64);
    let stable = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(stable.allocations, idle.allocations);
    assert_eq!(h.events.child(root).unwrap(), Some(child));
}

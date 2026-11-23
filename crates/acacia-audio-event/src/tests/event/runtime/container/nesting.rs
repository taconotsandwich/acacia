use super::*;
use acacia_audio_device::instrument::InstrumentInternal as _;

const LOW: f32 = 0.25;
const HIGH: f32 = 0.125;
const BLEND: f32 = LOW + HIGH;

fn layer_event(path: &str) -> EventLayer {
    EventLayer {
        event: Some(path.into()),
        ..Default::default()
    }
}

fn layer_clip(path: &str) -> EventLayer {
    EventLayer {
        clip: path.into(),
        ..Default::default()
    }
}

fn layered(layers: Vec<EventLayer>) -> Instrument {
    Instrument::Layered { layers }
}

fn multi(selection: SelectionMode, clips: &[&str], events: &[&str]) -> Instrument {
    Instrument::Multi {
        clips: clips.iter().map(|clip| clip.to_string()).collect(),
        selection,
        events: events.iter().map(|event| event.to_string()).collect(),
        sequence: None,
    }
}

fn named(name: &str, instrument: Instrument) -> AudioEventDefinition {
    let mut event = definition(instrument);
    event.name = name.into();
    event
}

/// One layer through an event and one as a clip, summing to `BLEND`.
fn blend() -> AudioEventDefinition {
    named(
        "blend",
        layered(vec![layer_event("low"), layer_clip("high")]),
    )
}

fn harness() -> Harness {
    let mut h = Harness::new(256);
    leaf(&mut h, "low", LOW);
    tone(&mut h, "high", 480_000, HIGH);
    h
}

fn layer_child(h: &Harness, root: AudioEventId, index: usize) -> AudioEventId {
    h.events
        .instances
        .get(&root)
        .unwrap()
        .nested
        .children
        .layers[index]
        .id
}

fn run_until_stopped(h: &mut Harness, id: AudioEventId) {
    for _ in 0..64 {
        if h.events.state(id) == EventState::Stopped {
            return;
        }
        h.render(64);
        h.tick();
    }
    assert_eq!(h.events.state(id), EventState::Stopped);
}

fn error_of(h: &Harness, id: AudioEventId) -> String {
    h.events.instance(id).unwrap().error().unwrap().to_owned()
}

#[test]
fn random_over_sequence_over_blend_renders() {
    let mut h = harness();
    asset(&mut h, "blend", blend());
    asset(
        &mut h,
        "sequence",
        named(
            "sequence",
            multi(SelectionMode::Sequential, &[], &["blend", "low"]),
        ),
    );
    let random = Arc::new(named(
        "random",
        multi(SelectionMode::Random, &[], &["sequence"]),
    ));
    let root = h.events.create(Arc::clone(&random)).unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let sequence = h.events.child(root).unwrap().unwrap();
    let inner = h.events.child(sequence).unwrap().unwrap();
    assert_eq!(h.events.instance(inner).unwrap().definition.name, "blend");
    level(&h.render(1024), BLEND);
    h.tick();
    level(&h.render(1024), BLEND);
    assert_eq!(h.events.state(root), EventState::Playing);

    // The sequence remembers its position across starts of the tree.
    h.events.stop(root, Fade::NONE).unwrap();
    run_until_stopped(&mut h, root);
    h.render(64);
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let sequence = h.events.child(root).unwrap().unwrap();
    let inner = h.events.child(sequence).unwrap().unwrap();
    assert_eq!(h.events.instance(inner).unwrap().asset_reference(), "low");
    level(&h.render(1024), LOW);
}

#[test]
fn a_tree_ends_with_its_leaves() {
    let mut h = harness();
    tone(&mut h, "short", 480, HIGH);
    let mut short = definition(Instrument::Single {
        clip: "short".into(),
    });
    short.name = "short".into();
    asset(&mut h, "short", short);
    asset(
        &mut h,
        "blend",
        named("blend", layered(vec![layer_event("short")])),
    );
    let root = begin(
        &mut h,
        named("root", multi(SelectionMode::Random, &[], &["blend"])),
    );
    h.tick();
    assert_eq!(h.events.instances.len(), 3);
    run_until_stopped(&mut h, root);
    assert_eq!(h.events.instances.len(), 1);
    assert_eq!(h.events.child(root).unwrap(), None);
}

#[test]
fn clips_come_before_events_in_selection_order() {
    let mut h = harness();
    let root = begin(
        &mut h,
        named(
            "steps",
            multi(SelectionMode::Sequential, &["high"], &["low"]),
        ),
    );
    for (child, amplitude) in [(false, HIGH), (true, LOW), (false, HIGH)] {
        h.tick();
        assert_eq!(h.events.child(root).unwrap().is_some(), child);
        level(&h.render(256), amplitude);
        h.events.stop(root, Fade::NONE).unwrap();
        run_until_stopped(&mut h, root);
        h.render(64);
        h.events.start(root, Quantization::Immediate).unwrap();
    }
}

#[test]
fn random_selection_reaches_clips_and_events() {
    let mut h = harness();
    leaf(&mut h, "other", 0.5);
    let root = begin(
        &mut h,
        named(
            "any",
            multi(SelectionMode::Random, &["high"], &["low", "other"]),
        ),
    );
    let mut seen = [false; 3];
    for _ in 0..64 {
        h.tick();
        match h.events.child(root).unwrap() {
            None => seen[0] = true,
            Some(child) => match h.events.instance(child).unwrap().asset_reference() {
                "low" => seen[1] = true,
                _ => seen[2] = true,
            },
        }
        h.events.stop(root, Fade::NONE).unwrap();
        run_until_stopped(&mut h, root);
        h.events.start(root, Quantization::Immediate).unwrap();
    }
    assert_eq!(seen, [true; 3]);
}

#[test]
fn stopping_while_a_chosen_event_loads_ends_the_event_and_selects_again() {
    let mut h = harness();
    let loading = Handle::new(AssetId::new());
    loading.set_loading();
    h.definitions.insert("slow".into(), loading);
    let root = begin(
        &mut h,
        named(
            "slow",
            multi(SelectionMode::Sequential, &[], &["slow", "low"]),
        ),
    );
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), None);
    assert_eq!(h.events.state(root), EventState::Playing);
    h.events.stop(root, Fade::NONE).unwrap();
    run_until_stopped(&mut h, root);
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.instance(child).unwrap().asset_reference(), "low");
}

#[test]
fn a_keyed_off_start_still_reaches_the_selected_event() {
    let mut h = harness();
    let root = begin(
        &mut h,
        named("keyed", multi(SelectionMode::Sequential, &[], &["low"])),
    );
    h.events.key_off(root).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    assert!(h.events.instance(child).unwrap().key_off);
    assert_eq!(h.events.state(root), EventState::Playing);
}

#[test]
fn a_cycle_through_entries_is_rejected() {
    let mut h = harness();
    asset(
        &mut h,
        "cycle",
        named("cycle", multi(SelectionMode::Sequential, &[], &["blend"])),
    );
    asset(
        &mut h,
        "blend",
        named("blend", layered(vec![layer_event("cycle")])),
    );
    let cycle = h.definitions["cycle"].get().unwrap();
    let root = h.events.create(cycle).unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    run_until_stopped(&mut h, root);
    let error = error_of(&h, root);
    assert!(error.contains("event reference cycle"), "{error}");
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn a_layer_naming_its_own_event_is_rejected_and_silences_the_event() {
    let mut h = harness();
    asset(
        &mut h,
        "own",
        named("own", layered(vec![layer_clip("high"), layer_event("own")])),
    );
    let own = h.definitions["own"].get().unwrap();
    let root = h.events.create(own).unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let error = error_of(&h, root);
    assert!(error.contains("event reference cycle"), "{error}");
    run_until_stopped(&mut h, root);
    h.render(1024);
    level(&h.render(64), 0.0);
}

#[test]
fn a_bank_closure_reaches_every_leaf_of_a_nested_container() {
    fn loaded<T: acacia_core::Asset>(value: T) -> Handle<T> {
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(value);
        handle
    }
    fn clip(amplitude: f32) -> Handle<AudioClip> {
        loaded(AudioClip::buffered(
            vec![amplitude; 480].into(),
            48_000,
            1,
            480,
            0.01,
        ))
    }
    let mut h = Harness::new(32);
    let banks = h.audio.banks().clone();
    let clips = banks.create("clips").unwrap();
    let definitions = banks.create("definitions").unwrap();
    let low = clip(LOW);
    let high = clip(HIGH);
    let single = loaded(definition(Instrument::Single {
        clip: low.id().to_string(),
    }));
    let inner = loaded(definition(layered(vec![
        layer_event(&single.id().to_string()),
        layer_clip(&high.id().to_string()),
    ])));
    let sequence = loaded(named(
        "sequence",
        multi(SelectionMode::Sequential, &[], &[&inner.id().to_string()]),
    ));
    for (name, handle) in [("low", &low), ("high", &high)] {
        let asset = AudioBankAsset::try_from(handle).unwrap();
        banks.insert(clips, name, asset).unwrap();
    }
    for (name, handle) in [
        ("single", &single),
        ("blend", &inner),
        ("sequence", &sequence),
    ] {
        let asset = AudioBankAsset::try_from(handle).unwrap();
        banks.insert(definitions, name, asset).unwrap();
    }
    let root = h
        .events
        .create(Arc::new(named(
            "random",
            multi(SelectionMode::Random, &[], &[&sequence.id().to_string()]),
        )))
        .unwrap();
    low.set_missing();
    high.set_missing();
    single.set_missing();
    inner.set_missing();
    sequence.set_missing();
    h.events.start(root, Quantization::Immediate).unwrap();
    for bank in [clips, definitions] {
        assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
        banks.unload(bank).unwrap();
    }
    h.tick();
    level(&h.render(64), BLEND);
    h.render(1024);
    h.tick();
    run_until_stopped(&mut h, root);
    h.render(64);
    for bank in [clips, definitions] {
        assert!(banks.info(bank).is_err());
    }
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
}

#[test]
fn clip_and_event_layers_start_on_the_same_sample() {
    let mut h = harness();
    h.beat.set_bpm(120.0).unwrap();
    h.render(64);
    let root = h.events.create(Arc::new(blend())).unwrap();
    h.events.start(root, Quantization::NextBeat).unwrap();
    h.tick();
    let child = layer_child(&h, root, 0);
    let start = h.events.instance(child).unwrap().start_at.clone().unwrap();
    assert_eq!(start.dsp_sample(), 24_000);
    let mut output = Vec::new();
    while output.len() < 2 * 25_000 {
        output.extend(h.render(256));
        h.tick();
    }
    let boundary = 2 * (24_000 - 64);
    level(&output[..boundary], 0.0);
    level(&output[boundary..], BLEND);
}

#[test]
fn a_layer_waits_for_every_asset() {
    let mut h = harness();
    let loading: Handle<AudioEventDefinition> = Handle::new(AssetId::new());
    loading.set_loading();
    h.definitions.insert("slow".into(), loading.clone());
    let root = begin(
        &mut h,
        named(
            "blend",
            layered(vec![layer_clip("high"), layer_event("slow")]),
        ),
    );
    h.tick();
    level(&h.render(64), 0.0);
    assert!(h.events.instance(root).unwrap().voices.is_empty());
    loading.set_loaded(named("low", Instrument::Single { clip: "low".into() }));
    h.tick();
    level(&h.render(64), BLEND);
}

#[test]
fn a_layer_child_follows_the_event_and_its_layer() {
    let mut h = harness();
    let root = begin(
        &mut h,
        named(
            "blend",
            layered(vec![EventLayer {
                volume: 0.5,
                playback_rate: 2.0,
                ..layer_event("low")
            }]),
        ),
    );
    h.tick();
    let child = layer_child(&h, root, 0);
    let inherited = &h.events.instance(child).unwrap().inherited;
    assert_eq!((inherited.volume, inherited.playback_rate), (0.5, 2.0));
    level(&h.render(64), LOW * 0.5);
    h.events.set_volume(root, 0.5).unwrap();
    h.events.set_playback_rate(root, 1.5).unwrap();
    h.tick();
    let inherited = &h.events.instance(child).unwrap().inherited;
    assert_eq!((inherited.volume, inherited.playback_rate), (0.25, 3.0));
    h.render(1024);
    level(&h.render(64), LOW * 0.25);
}

#[test]
fn a_stopping_event_fades_its_layers_and_ends_after_them() {
    let mut h = harness();
    let root = begin(&mut h, blend());
    h.tick();
    let child = layer_child(&h, root, 0);
    level(&h.render(1024), BLEND);
    h.events.stop(root, fade()).unwrap();
    h.tick();
    assert_eq!(h.events.state(child), EventState::Stopping);
    let output = h.render(FADE_FRAMES / 2);
    let halfway = output[output.len() - 1];
    assert!(
        (halfway - gain(BLEND) * 0.5).abs() < 1e-3,
        "{halfway} != {}",
        gain(BLEND) * 0.5
    );
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopping);
    h.render(FADE_FRAMES / 2);
    run_until_stopped(&mut h, root);
    assert!(h.events.instance(child).is_none());
    level(&h.render(64), 0.0);
}

#[test]
fn pause_and_key_off_reach_layer_children() {
    let mut h = harness();
    let root = begin(&mut h, blend());
    h.tick();
    let child = layer_child(&h, root, 0);
    level(&h.render(64), BLEND);
    h.events.pause(root).unwrap();
    h.tick();
    assert!(h.events.instance(child).unwrap().inherited.paused);
    h.render(1024);
    level(&h.render(64), 0.0);
    h.events.resume(root).unwrap();
    h.tick();
    h.render(1024);
    level(&h.render(64), BLEND);
    h.events.key_off(root).unwrap();
    h.tick();
    assert!(h.events.instance(child).unwrap().key_off);
}

#[test]
fn a_missing_layer_event_stops_the_event_before_any_voice_starts() {
    let mut h = harness();
    let root = begin(
        &mut h,
        named(
            "blend",
            layered(vec![layer_clip("high"), layer_event("absent")]),
        ),
    );
    h.tick();
    assert!(error_of(&h, root).contains("absent"));
    assert!(h.events.instance(root).unwrap().voices.is_empty());
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);
    level(&h.render(64), 0.0);
}

#[test]
fn at_capacity_a_blend_stops_with_every_layer_it_started() {
    let mut h = harness();
    h.events.capacity = 2;
    let root = begin(
        &mut h,
        named(
            "blend",
            layered(vec![layer_event("low"), layer_event("low")]),
        ),
    );
    h.tick();
    let error = error_of(&h, root);
    assert!(error.contains("capacity"), "{error}");
    run_until_stopped(&mut h, root);
    assert_eq!(h.events.instances.len(), 1);
    h.render(64);
    level(&h.render(64), 0.0);
}

#[test]
fn a_layer_child_failing_after_its_start_leaves_the_others_playing() {
    let mut h = harness();
    asset(
        &mut h,
        "broken",
        named(
            "broken",
            Instrument::Single {
                clip: "absent".into(),
            },
        ),
    );
    let root = begin(
        &mut h,
        named(
            "blend",
            layered(vec![layer_event("broken"), layer_clip("high")]),
        ),
    );
    h.tick();
    h.tick();
    assert_eq!(h.events.state(root), EventState::Playing);
    assert!(error_of(&h, root).contains("absent"));
    level(&h.render(1024), HIGH);
    h.tick();
    assert!(
        h.events
            .instances
            .get(&root)
            .unwrap()
            .nested
            .children
            .is_empty()
    );
}

#[test]
fn an_event_entry_rules_out_seeking_and_authored_transitions() {
    let mut h = harness();
    let root = begin(&mut h, blend());
    h.tick();
    let error = h.events.set_timeline_position(root, 0.1).unwrap_err();
    assert!(
        error.to_string().contains("no seekable timeline"),
        "{error}"
    );
    assert!(!blend().instrument.has_clip_timeline());
    assert!(layered(vec![layer_clip("high")]).has_clip_timeline());
    assert!(layered(vec![layer_clip("high")]).has_seekable_timeline());
    assert!(!multi(SelectionMode::Random, &["high"], &["low"]).has_clip_timeline());
    assert!(multi(SelectionMode::Random, &["high"], &[]).has_clip_timeline());
}

#[test]
fn a_finished_blend_starts_again() {
    let mut h = harness();
    tone(&mut h, "short", 480, HIGH);
    let root = begin(
        &mut h,
        named(
            "blend",
            layered(vec![layer_event("low"), layer_clip("short")]),
        ),
    );
    h.tick();
    let first = layer_child(&h, root, 0);
    h.events.stop(root, Fade::NONE).unwrap();
    run_until_stopped(&mut h, root);
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    assert_ne!(layer_child(&h, root, 0), first);
    level(&h.render(64), LOW + HIGH);
}

#[test]
fn nesting_does_not_depend_on_the_block_size() {
    fn rendered(block: usize) -> Vec<f32> {
        let mut h = Harness::new(4096);
        leaf(&mut h, "low", LOW);
        tone(&mut h, "high", 1_000, HIGH);
        asset(&mut h, "blend", blend());
        begin(
            &mut h,
            named("root", multi(SelectionMode::Random, &[], &["blend"])),
        );
        h.tick();
        let mut output = Vec::new();
        while output.len() < 2 * 4_096 {
            output.extend(h.render(block));
            h.tick();
        }
        output.truncate(2 * 4_096);
        output
    }
    let expected = rendered(1024);
    level(&expected[..2 * 1_000], BLEND);
    level(&expected[2 * 1_000..], LOW);
    for block in [32, 64, 128, 480] {
        assert_eq!(rendered(block), expected, "block {block}");
    }
}

#[test]
fn a_playing_tree_ticks_as_cheaply_as_a_nested_parent() {
    let mut nested = harness();
    begin(
        &mut nested,
        definition(Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "low".into(),
            parameters: Default::default(),
        }),
    );
    nested.tick();
    nested.render(64);
    nested.tick();
    nested.render(64);
    let idle =
        acacia_benchmark_support::counting_alloc::measure_memory_operations(|| nested.tick());

    let mut h = harness();
    asset(&mut h, "blend", blend());
    begin(
        &mut h,
        named("root", multi(SelectionMode::Random, &[], &["blend"])),
    );
    h.tick();
    h.render(64);
    h.tick();
    h.render(64);
    let stable = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(stable.allocations, idle.allocations);
    level(&h.render(64), BLEND);
}

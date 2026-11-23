use super::*;
use crate::event::music::music_boundary;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::AudioEventDefinition;
use acacia_audio_device::Instrument;
use acacia_audio_device::Marker;
use acacia_audio_device::schema::SwitchCase;
use acacia_audio_device::{
    event::music_switch::MusicRuleMatch, event::music_switch::MusicSwitchContainer,
    event::music_switch::MusicTransitionRule, event::stinger::MusicSync, event::tempo::SegmentCues,
};
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::clock::beat_clock::BeatClockInternal;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;

#[path = "switch_control.rs"]
mod control;
#[path = "switch_inherit.rs"]
mod inherit;

const SECOND: usize = 48_000;
const BEAT: u64 = 24_000;
const BAR: u64 = 96_000;
const BLOCKS: [usize; 3] = [64, 480, 1024];
const PAN: f32 = std::f32::consts::FRAC_1_SQRT_2;
const ANY: MusicRuleMatch = MusicRuleMatch::Any;

fn named(label: &str) -> MusicRuleMatch {
    MusicRuleMatch::Case {
        label: label.into(),
    }
}

fn rule(from: MusicRuleMatch, to: MusicRuleMatch, sync: MusicSync) -> MusicTransitionRule {
    MusicTransitionRule {
        from,
        to,
        sync,
        fade_out: Fade::NONE,
        fade_in: Fade::NONE,
        bridge: None,
        destination_marker: None,
    }
}

fn container(rules: Vec<MusicTransitionRule>) -> MusicSwitchContainer {
    MusicSwitchContainer {
        parameter: "surface".into(),
        cases: ["grass", "stone", "water"]
            .map(|label| SwitchCase {
                label: label.into(),
                event: label.into(),
            })
            .into(),
        default_event: None,
        rules,
        stingers: Default::default(),
        child: Default::default(),
    }
}

fn switching(switch: MusicSwitchContainer) -> AudioEventDefinition {
    let mut data = definition(Instrument::MusicSwitch(switch));
    data.name = "music".into();
    data.parameters = vec![ParameterDefinition {
        name: "surface".into(),
        kind: ParameterKind::Labeled {
            labels: ["grass", "stone", "water", "nothing"]
                .map(String::from)
                .into(),
            default: 0,
        },
        flags: ParameterFlags::empty(),
    }];
    data
}

/// A switch whose every move goes by `sync`.
fn every_move(sync: MusicSync) -> AudioEventDefinition {
    switching(container(vec![rule(ANY, ANY, sync)]))
}

fn segment(name: &str) -> AudioEventDefinition {
    let mut data = definition(Instrument::Single { clip: name.into() });
    data.name = name.into();
    data
}

/// "grass" holds one level for eight seconds. "stone" is a one second ramp and
/// "water" a two second one, so their samples name their frames.
fn harness() -> Harness {
    let mut h = Harness::new(256);
    h.clip("grass", 8 * SECOND);
    ramp(&mut h, "stone", SECOND);
    ramp(&mut h, "water", 2 * SECOND);
    for name in ["grass", "stone", "water"] {
        define(&mut h, name, segment(name));
    }
    h
}

fn silent(h: &mut Harness, path: &str, frames: usize) {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(AudioClip::buffered(
        vec![0.0; frames].into(),
        48_000,
        1,
        frames as u64,
        frames as f64 / 48_000.0,
    ));
    h.clips.insert(path.into(), handle);
}

fn select(h: &mut Harness, root: AudioEventId, label: &str) {
    h.events
        .set_parameter_label(root, "surface", label)
        .unwrap();
}

/// Render in blocks up to `sample`. From the start of the clock, a frame of the
/// result is a sample.
fn render_to(h: &mut Harness, sample: u64, block: usize) -> Vec<f32> {
    let mut output = Vec::new();
    while h.beat.clock_sample() < sample {
        output.extend(h.render(block));
        h.tick();
    }
    output
}

fn retiring(h: &Harness, root: AudioEventId) -> usize {
    let root = h.events.instances.get(&root).unwrap();
    root.nested.children.retiring.len()
}

fn error_of(h: &Harness, root: AudioEventId) -> Option<String> {
    h.events.instance(root).unwrap().error().map(String::from)
}

fn settle(h: &mut Harness) {
    h.tick();
    h.render(480);
    h.tick();
    h.tick();
}

/// Where the playing segment would leave for `sync`, as the matrix asks it.
fn boundary_of(h: &mut Harness, root: AudioEventId, sync: &MusicSync) -> u64 {
    let child = h.events.child(root).unwrap().expect("a playing segment");
    let segment = h.events.instance(child).unwrap();
    music_boundary(
        segment,
        sync,
        Quantization::Immediate,
        &h.audio,
        &mut h.beat,
    )
    .unwrap()
    .expect("a sync point")
    .dsp_sample()
}

/// One frame of a one second ramp is about 1.5e-5, so this tells neighbouring
/// frames apart.
fn exact(output: &[f32], sample: u64, mono: f32, what: &str) {
    let actual = output[sample as usize * 2];
    let expected = mono * PAN;
    assert!(
        (actual - expected).abs() < 2.0e-6,
        "{what}: sample {sample} is {actual}, not {expected}"
    );
}

fn about(output: &[f32], sample: u64, mono: f32, what: &str) {
    let actual = output[sample as usize * 2];
    let expected = mono * PAN;
    assert!(
        (actual - expected).abs() < 0.01,
        "{what}: sample {sample} is {actual}, not about {expected}"
    );
}

fn stone(frame: u64) -> f32 {
    frame as f32 / SECOND as f32
}

fn water(frame: u64) -> f32 {
    frame as f32 / (2 * SECOND) as f32
}

/// "grass" plays up to `boundary` and "stone" comes in on it, from its start.
fn assert_hands_over(output: &[f32], boundary: u64, what: &str) {
    exact(output, boundary - 1, 0.5, what);
    exact(output, boundary, stone(0), what);
    exact(output, boundary + 1, stone(1), what);
    exact(output, boundary + 480, stone(480), what);
}

/// Start `data`, select `label` at about `lead`, and render past `boundary`.
fn move_at(
    h: &mut Harness,
    data: AudioEventDefinition,
    lead: u64,
    label: &str,
    boundary: u64,
    block: usize,
) -> (AudioEventId, Vec<f32>) {
    let root = begin(h, data);
    let mut output = render_to(h, lead, block);
    select(h, root, label);
    h.tick();
    output.extend(render_to(h, boundary + 1024, block));
    (root, output)
}

#[test]
fn each_rule_fires_on_the_sample_of_its_sync_point() {
    let cases = [
        (MusicSync::Immediate, None),
        (MusicSync::NextBeat, Some(BEAT)),
        (MusicSync::NextBar, Some(BAR)),
        (MusicSync::NextCue { name: "cue".into() }, Some(60_000)),
        (MusicSync::ExitCue, Some(84_000)),
    ];
    for (sync, expected) in cases {
        for block in BLOCKS {
            let what = format!("{sync:?} block {block}");
            let mut h = harness();
            let mut grass = segment("grass");
            grass.timeline.markers = vec![Marker {
                name: "cue".into(),
                position_seconds: 1.25,
            }];
            grass.timeline.cues = Some(SegmentCues {
                entry_seconds: 0.0,
                exit_seconds: Some(1.75),
            });
            define(&mut h, "grass", grass);
            let moving = rule(named("grass"), named("stone"), sync.clone());
            let root = begin(&mut h, switching(container(vec![moving])));
            let mut output = render_to(&mut h, 9_600, block);
            let boundary = boundary_of(&mut h, root, &sync);
            assert_eq!(
                boundary,
                expected.unwrap_or_else(|| h.beat.clock_sample()),
                "{what}"
            );
            select(&mut h, root, "stone");
            h.tick();
            output.extend(render_to(&mut h, boundary + 1024, block));
            assert_hands_over(&output, boundary, &what);
            assert_eq!(child_name(&h, root).as_deref(), Some("stone"), "{what}");
            assert_eq!(error_of(&h, root), None, "{what}");
            settle(&mut h);
            assert_eq!(retiring(&h, root), 0, "{what}");
            assert_eq!(h.events.instances.len(), 2, "{what}");
        }
    }
}

#[test]
fn a_rule_naming_both_labels_beats_one_naming_either_and_any_goes_last() {
    let sync = || MusicSync::Immediate;
    let switch = container(vec![
        rule(ANY, ANY, sync()),
        rule(ANY, named("stone"), sync()),
        rule(named("grass"), ANY, sync()),
        rule(named("grass"), named("stone"), sync()),
        rule(named("water"), ANY, sync()),
    ]);
    let found = |from, to| switch.rule_for(from, to);
    assert_eq!(found(Some("grass"), Some("stone")), Some(3));
    assert_eq!(found(Some("grass"), Some("water")), Some(2));
    assert_eq!(found(Some("stone"), Some("stone")), Some(1));
    assert_eq!(found(Some("stone"), Some("grass")), Some(0));
    // A named source and a named destination rank the same.
    assert_eq!(found(Some("water"), Some("stone")), Some(1), "listed first");
    let swapped = container(vec![
        rule(named("water"), ANY, sync()),
        rule(ANY, named("stone"), sync()),
    ]);
    assert_eq!(swapped.rule_for(Some("water"), Some("stone")), Some(0));
    // Content no case names matches `Any` and nothing else.
    assert_eq!(found(None, Some("stone")), Some(1));
    assert_eq!(found(Some("grass"), None), Some(2));
    assert_eq!(found(None, None), Some(0));
    let strict = container(vec![rule(named("grass"), named("stone"), sync())]);
    assert_eq!(strict.rule_for(None, Some("stone")), None);
    assert_eq!(strict.rule_for(Some("grass"), None), None);
    assert_eq!(strict.rule_for(Some("grass"), Some("water")), None);
    assert_eq!(container(Vec::new()).rule_for(Some("grass"), None), None);
}

#[test]
fn a_move_follows_the_rule_that_wins() {
    let bar = |from, to| rule(from, to, MusicSync::NextBar);
    let beat = |from, to| rule(from, to, MusicSync::NextBeat);
    let grass = || named("grass");
    let stone = || named("stone");
    let cases = [
        (vec![bar(ANY, ANY), beat(grass(), stone())], BEAT),
        (vec![beat(ANY, ANY), bar(ANY, stone())], BAR),
        (vec![beat(ANY, stone()), bar(grass(), ANY)], BEAT),
        (vec![bar(grass(), ANY), beat(ANY, stone())], BAR),
        (vec![beat(named("water"), stone()), bar(ANY, ANY)], BAR),
    ];
    for (rules, boundary) in cases {
        for block in BLOCKS {
            let what = format!("{rules:?} block {block}");
            let mut h = harness();
            let data = switching(container(rules.clone()));
            let (_, output) = move_at(&mut h, data, 9_600, "stone", boundary, block);
            assert_hands_over(&output, boundary, &what);
        }
    }
}

#[test]
fn with_no_rule_the_music_moves_at_once() {
    for block in BLOCKS {
        let mut h = harness();
        let root = begin(&mut h, switching(container(Vec::new())));
        let mut output = render_to(&mut h, 9_600, block);
        let boundary = h.beat.clock_sample();
        select(&mut h, root, "stone");
        h.tick();
        output.extend(render_to(&mut h, boundary + 1024, block));
        assert_hands_over(&output, boundary, "no rule");
    }
}

#[test]
fn the_fades_of_a_rule_cross_at_its_sync_point() {
    let mut fading = rule(ANY, ANY, MusicSync::NextBeat);
    fading.fade_out = Fade::linear(0.1);
    fading.fade_in = Fade::linear(0.1);
    for block in BLOCKS {
        let mut h = harness();
        silent(&mut h, "stone", SECOND);
        let data = switching(container(vec![fading.clone()]));
        let (_, output) = move_at(&mut h, data, 9_600, "stone", BEAT + 4_800, block);
        about(&output, BEAT - 1, 0.5, "going out");
        about(&output, BEAT + 2_400, 0.25, "going out");
        about(&output, BEAT + 4_800, 0.0, "gone");

        let mut h = harness();
        silent(&mut h, "grass", 8 * SECOND);
        h.clip("stone", SECOND);
        let data = switching(container(vec![fading.clone()]));
        let (_, output) = move_at(&mut h, data, 9_600, "stone", BEAT + 4_800, block);
        about(&output, BEAT, 0.0, "coming in");
        about(&output, BEAT + 2_400, 0.25, "coming in");
        about(&output, BEAT + 4_800, 0.5, "come in");
    }
}

#[test]
fn a_rule_enters_the_destination_at_its_marker_or_else_at_its_entry_cue() {
    for block in BLOCKS {
        let mut h = harness();
        let mut stone_event = segment("stone");
        stone_event.timeline.markers = vec![Marker {
            name: "verse".into(),
            position_seconds: 0.25,
        }];
        stone_event.timeline.cues = Some(SegmentCues {
            entry_seconds: 0.5,
            exit_seconds: None,
        });
        define(&mut h, "stone", stone_event);
        let mut marked = rule(ANY, ANY, MusicSync::NextBeat);
        marked.destination_marker = Some("verse".into());
        let data = switching(container(vec![marked]));
        let (_, output) = move_at(&mut h, data, 9_600, "stone", BEAT, block);
        exact(&output, BEAT - 1, 0.5, "marker");
        exact(&output, BEAT, stone(12_000), "marker");
        exact(&output, BEAT + 1, stone(12_001), "marker");

        let mut h = harness();
        let mut stone_event = segment("stone");
        stone_event.timeline.cues = Some(SegmentCues {
            entry_seconds: 0.5,
            exit_seconds: None,
        });
        define(&mut h, "stone", stone_event);
        let data = every_move(MusicSync::NextBeat);
        let (_, output) = move_at(&mut h, data, 9_600, "stone", BEAT, block);
        exact(&output, BEAT, stone(24_000), "entry cue");
        exact(&output, BEAT + 1, stone(24_001), "entry cue");
    }
}

/// A switch that moves on the next beat through the ramp "bridge".
fn over_a_bridge(h: &mut Harness, entry_seconds: f64, exit_seconds: f64) -> AudioEventDefinition {
    ramp(h, "bridge", SECOND);
    let mut bridge = segment("bridge");
    bridge.timeline.cues = Some(SegmentCues {
        entry_seconds,
        exit_seconds: Some(exit_seconds),
    });
    define(h, "bridge", bridge);
    let mut bridged = rule(ANY, ANY, MusicSync::NextBeat);
    bridged.bridge = Some("bridge".into());
    switching(container(vec![bridged]))
}

#[test]
fn a_bridge_plays_from_the_sync_point_to_its_exit_cue() {
    // From the top, and from an entry cue, which its exit is measured from.
    for (entry, exit, first, arrival) in [(0.0, 0.5, 0, 48_000), (0.25, 0.5, 12_000, 36_000)] {
        for block in BLOCKS {
            let what = format!("entry {entry} block {block}");
            let mut h = harness();
            let data = over_a_bridge(&mut h, entry, exit);
            let root = begin(&mut h, data);
            let mut output = render_to(&mut h, 9_600, block);
            select(&mut h, root, "stone");
            h.tick();
            output.extend(render_to(&mut h, BEAT + 1024, block));
            assert_eq!(child_name(&h, root).as_deref(), Some("bridge"), "{what}");
            output.extend(render_to(&mut h, arrival + 1024, block));

            exact(&output, BEAT - 1, 0.5, &what);
            exact(&output, BEAT, stone(first), &what);
            exact(&output, BEAT + 1, stone(first + 1), &what);
            let last = first + arrival - BEAT - 1;
            exact(&output, arrival - 1, stone(last), &what);
            exact(&output, arrival, stone(0), &what);
            exact(&output, arrival + 1, stone(1), &what);
            assert_eq!(child_name(&h, root).as_deref(), Some("stone"), "{what}");
            settle(&mut h);
            assert_eq!(retiring(&h, root), 0, "{what}");
            assert_eq!(h.events.instances.len(), 2, "{what}");
        }
    }
}

#[test]
fn the_fades_of_a_rule_cross_at_both_ends_of_its_bridge() {
    for block in BLOCKS {
        let mut h = harness();
        silent(&mut h, "grass", 8 * SECOND);
        silent(&mut h, "stone", SECOND);
        let mut data = over_a_bridge(&mut h, 0.0, 0.5);
        h.clip("bridge", SECOND);
        let Instrument::MusicSwitch(switch) = &mut data.instrument else {
            unreachable!()
        };
        switch.rules[0].fade_out = Fade::linear(0.1);
        switch.rules[0].fade_in = Fade::linear(0.1);
        let (_, output) = move_at(&mut h, data, 9_600, "stone", 48_000 + 4_800, block);
        about(&output, BEAT, 0.0, "coming in");
        about(&output, BEAT + 2_400, 0.25, "coming in");
        about(&output, BEAT + 4_800, 0.5, "come in");
        about(&output, 48_000 - 1, 0.5, "going out");
        about(&output, 48_000 + 2_400, 0.25, "going out");
        about(&output, 48_000 + 4_800, 0.0, "gone");
    }
}

#[test]
fn cases_sharing_an_event_keep_it_playing_and_their_own_rules() {
    let mut switch = container(vec![
        rule(named("grass"), named("water"), MusicSync::NextBar),
        rule(named("stone"), named("water"), MusicSync::NextBeat),
    ]);
    switch.cases[1].event = "grass".into();
    let mut h = harness();
    let root = begin(&mut h, switching(switch));
    let child = h.events.child(root).unwrap();
    let mut output = render_to(&mut h, 4_800, 480);
    select(&mut h, root, "stone");
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), child);
    assert_eq!(h.events.instances.len(), 2);
    output.extend(render_to(&mut h, 9_600, 480));
    select(&mut h, root, "water");
    h.tick();
    output.extend(render_to(&mut h, BEAT + 1024, 480));
    exact(&output, BEAT - 1, 0.5, "the same event");
    exact(&output, BEAT, water(0), "by the rule of its case");
    exact(&output, BEAT + 1, water(1), "by the rule of its case");
}

#[test]
fn a_label_no_case_names_plays_the_default_event_which_only_any_matches() {
    let mut switch = container(vec![
        rule(named("grass"), ANY, MusicSync::NextBar),
        rule(ANY, named("stone"), MusicSync::NextBeat),
    ]);
    switch.default_event = Some("water".into());
    let mut h = harness();
    let root = begin(&mut h, switching(switch));
    let mut output = render_to(&mut h, 9_600, 480);
    select(&mut h, root, "nothing");
    h.tick();
    output.extend(render_to(&mut h, BAR + 1024, 480));
    exact(&output, BAR - 1, 0.5, "to the default");
    exact(&output, BAR, water(0), "to the default");
    assert_eq!(child_name(&h, root).as_deref(), Some("water"));

    select(&mut h, root, "stone");
    h.tick();
    let next = BAR + BEAT;
    output.extend(render_to(&mut h, next + 1024, 480));
    exact(&output, next - 1, water(next - BAR - 1), "from the default");
    exact(&output, next, stone(0), "from the default");
}

#[test]
fn the_first_segment_is_the_label_at_the_start_at_its_entry_cue() {
    let mut h = harness();
    let mut stone_event = segment("stone");
    stone_event.timeline.cues = Some(SegmentCues {
        entry_seconds: 0.25,
        exit_seconds: None,
    });
    define(&mut h, "stone", stone_event);
    let data = every_move(MusicSync::NextBar);
    let root = h.events.create(Arc::new(data)).unwrap();
    select(&mut h, root, "stone");
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let output = render_to(&mut h, 480, 480);
    assert_eq!(child_name(&h, root).as_deref(), Some("stone"));
    exact(&output, 0, stone(12_000), "entry cue");
    exact(&output, 1, stone(12_001), "entry cue");
}

#[test]
fn a_quantized_start_and_a_seek_before_it_reach_the_first_segment() {
    let mut h = harness();
    let mut switch = container(Vec::new());
    switch.cases[0].event = "stone".into();
    // Off the grid: a start on a beat line starts there.
    let mut output = h.render(64);
    let root = h.events.create(Arc::new(switching(switch))).unwrap();
    h.events.set_timeline_position(root, 0.25).unwrap();
    h.events.start(root, Quantization::NextBeat).unwrap();
    h.tick();
    output.extend(render_to(&mut h, BEAT + 1024, 480));
    exact(&output, BEAT - 1, 0.0, "before the start");
    exact(&output, BEAT, stone(12_000), "the start");
    exact(&output, BEAT + 1, stone(12_001), "the start");
}

#[test]
fn a_stopped_switch_starts_again_from_its_default_label() {
    let mut h = harness();
    let data = every_move(MusicSync::NextBeat);
    let (root, _) = move_at(&mut h, data, 9_600, "stone", BEAT, 480);
    assert_eq!(child_name(&h, root).as_deref(), Some("stone"));
    h.events.stop(root, Fade::NONE).unwrap();
    settle(&mut h);
    assert_eq!(h.events.state(root), EventState::Stopped);

    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(child_name(&h, root).as_deref(), Some("grass"));
    let lead = h.beat.clock_sample();
    h.render(480);
    h.tick();
    select(&mut h, root, "stone");
    h.tick();
    let boundary = lead.next_multiple_of(BEAT);
    let output = render_to(&mut h, boundary + 1024, 480);
    let landed = (boundary - lead - 480) as usize * 2;
    assert!(output[landed].abs() < 1.0e-6, "{}", output[landed]);
    assert!(output[landed - 2] > 0.3, "{}", output[landed - 2]);
    assert_eq!(child_name(&h, root).as_deref(), Some("stone"));
}

#[test]
fn a_segment_that_ends_before_a_far_sync_point_lets_the_next_start_at_once() {
    let mut h = harness();
    h.clip("grass", SECOND / 4);
    let data = every_move(MusicSync::NextBar);
    let (root, output) = move_at(&mut h, data, 9_600, "stone", 16_000, 480);
    exact(&output, 11_999, 0.5, "the end of the segment");
    assert_eq!(h.events.state(root), EventState::Playing);
    assert_eq!(child_name(&h, root).as_deref(), Some("stone"));
    let first = output
        .iter()
        .step_by(2)
        .skip(12_000)
        .position(|sample| *sample != 0.0);
    let first = 12_000 + first.expect("the next segment sounds") as u64;
    assert!(first < 14_000, "{first}");
    exact(
        &output,
        first + 1,
        output[first as usize * 2] / PAN + stone(1),
        "a ramp",
    );
}

#[test]
fn a_segment_that_ends_before_a_move_under_way_leaves_silence_up_to_it() {
    for block in BLOCKS {
        let mut h = harness();
        h.clip("grass", SECOND / 4);
        let data = every_move(MusicSync::NextBeat);
        let (root, output) = move_at(&mut h, data, 9_600, "stone", BEAT, block);
        assert!(
            output[12_000 * 2..BEAT as usize * 2]
                .iter()
                .all(|s| *s == 0.0)
        );
        exact(&output, BEAT, stone(0), "on its sample");
        exact(&output, BEAT + 1, stone(1), "on its sample");
        assert_eq!(child_name(&h, root).as_deref(), Some("stone"));
    }
}

#[test]
fn the_switch_ends_with_its_segment_when_nothing_else_is_selected() {
    let mut h = harness();
    h.clip("grass", SECOND / 4);
    let root = begin(&mut h, every_move(MusicSync::NextBar));
    render_to(&mut h, 14_400, 480);
    settle(&mut h);
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert_eq!(error_of(&h, root), None);
    assert_eq!(h.events.instances.len(), 1);
}

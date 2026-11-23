//! Every table reads back what it shows, and leaves the rest of a document alone.

use acacia_audio::{
    AudioEventDefinition, EventCommand, EventLayer, EventTransition, Fade, FadeShape, Instrument,
    Quantization, TimeStretchQuality, TransitionDestination, TransitionLatePolicy,
};
use acacia_audio_device::event::stinger::MusicSync;

use super::super::fields::{
    fade_text, parse_fade, parse_quantization, parse_sync, quantization_text, rows, sync_text,
};
use super::super::timeline::{
    ACTIONS, HIGH_QUALITY, LOOP, MARKERS, REGIONS, TEMPO, TRANSPOSE, apply_click, apply_text,
};
use super::super::timeline_rows::{
    actions_text, loop_text, markers_text, parse_actions, parse_loop, parse_markers, parse_regions,
    regions_text,
};
use super::super::transition_rows::{parse_transitions, transitions_text};
use super::super::transitions::apply_rows;
use super::{authored, event_playing, parse};

fn event() -> String {
    event_playing("one")
}

#[test]
fn markers_regions_and_loops_read_back_what_they_show() {
    // Document order stays: a marker's index is what its notices carry.
    let text = "0.6 chorus line\n0.1 intro";
    let markers = parse_markers(text).unwrap();
    assert_eq!(markers[0].name, "chorus line");
    assert_eq!(markers[0].position_seconds, 0.6);
    assert_eq!(markers[1].position_seconds, 0.1);
    assert_eq!(markers_text(&markers), text);

    let text = "0..0.5 verse\n0.5..1";
    let regions = parse_regions(text).unwrap();
    assert_eq!(regions[0].name, "verse");
    assert_eq!(regions[1].name, "");
    assert_eq!(regions_text(&regions), text);

    let region = parse_loop("0.25..0.75 groove").unwrap();
    assert_eq!(loop_text(region.as_ref()), "0.25..0.75 groove");
    assert_eq!(parse_loop("  ").unwrap(), None);
    assert_eq!(loop_text(None), "");

    assert!(parse_markers("0.1").is_err());
    assert!(parse_markers("soon intro").is_err());
    assert!(parse_regions("0.1 verse").is_err());
    assert!(parse_loop("a..b").is_err());
}

#[test]
fn actions_read_back_in_the_order_the_runtime_takes_them() {
    let text = "0.5 stop a, fade=0.25 ease_in\n0.1 start b, gain=0.5, pitch=2\n0.1 stop c\n0.1 set d, mode=3\n0.3 global cue=1";
    let actions = parse_actions(text).unwrap();
    let positions: Vec<f32> = actions.iter().map(|a| a.position_seconds).collect();
    assert_eq!(positions, [0.1, 0.1, 0.1, 0.3, 0.5]);
    // One position keeps the order it was written in.
    assert!(matches!(
        &actions[0].command,
        EventCommand::StartEvent { event, parameters }
            if event == "b" && parameters["pitch"] == 2.0
    ));
    assert!(matches!(&actions[1].command, EventCommand::StopEvent { event, .. } if event == "c"));
    assert!(matches!(
        &actions[4].command,
        EventCommand::StopEvent { fade, .. }
            if fade.seconds == 0.25 && fade.shape == FadeShape::EaseIn
    ));
    let shown = actions_text(&actions);
    assert_eq!(parse_actions(&shown).unwrap(), actions);
    assert!(shown.contains("0.1 stop c\n"), "{shown}");

    for refused in [
        "0.1",
        "soon start a",
        "0.1 hum a",
        "0.1 start",
        "0.1 stop a, soon",
        "0.1 set a",
        "0.1 global cue",
        "0.1 start a, gain",
    ] {
        assert!(parse_actions(refused).is_err(), "{refused}");
    }
}

/// The boundaries, spelled as the runtime spells them.
const BOUNDARIES: &[(&str, Quantization)] = &[
    ("immediate", Quantization::Immediate),
    ("next_beat", Quantization::NextBeat),
    ("next_half_beat", Quantization::NextHalfBeat),
    ("next_bar", Quantization::NextBar),
    ("next_beat_multiple 3", Quantization::NextBeatMultiple(3)),
    ("next_whole_note", Quantization::NextWholeNote),
    ("next_quarter_note", Quantization::NextQuarterNote),
    (
        "next_dotted_eighth_note",
        Quantization::NextDottedEighthNote,
    ),
    (
        "next_whole_note_triplet",
        Quantization::NextWholeNoteTriplet,
    ),
    ("next_tick", Quantization::NextTick),
    ("next_note_division 7", Quantization::NextNoteDivision(7)),
];

#[test]
fn a_quantization_reads_as_the_runtime_spells_it() {
    for (text, quantization) in BOUNDARIES {
        assert_eq!(parse_quantization("f", text).unwrap(), *quantization);
        assert_eq!(quantization_text(*quantization).unwrap(), *text);
    }
    assert!(parse_quantization("f", "soon").is_err());
    assert!(parse_quantization("f", "next_beat_multiple many").is_err());
    assert!(parse_quantization("f", "next_beat_multiple").is_err());
}

#[test]
fn a_fade_and_a_sync_read_back_what_they_show() {
    assert_eq!(parse_fade("f", "").unwrap(), Fade::NONE);
    assert_eq!(parse_fade("f", "0.5").unwrap(), Fade::linear(0.5));
    for shape in ["linear", "ease_in", "ease_out", "s_curve"] {
        let text = format!("0.5 {shape}");
        assert_eq!(fade_text(parse_fade("f", &text).unwrap()), text);
    }
    assert!(parse_fade("f", "-1").is_err());
    assert!(parse_fade("f", "0.5 sharp").is_err());
    assert!(parse_fade("f", "0.5 linear more").is_err());

    for text in [
        "immediate",
        "next_beat",
        "next_bar",
        "next_cue out",
        "exit_cue",
    ] {
        assert_eq!(sync_text(&parse_sync("f", text).unwrap()), text);
    }
    assert_eq!(
        parse_sync("f", "next_cue out").unwrap(),
        MusicSync::NextCue {
            name: "out".to_owned()
        }
    );
    assert!(parse_sync("f", "next_cue").is_err());
    assert!(parse_sync("f", "next_beat soon").is_err());
}

#[test]
fn a_row_shows_only_what_differs_from_the_runtime_s_defaults() {
    // The default the rows leave out is the one a document without the key loads.
    let table = "name = \"jump\"\n[destination]\ntype = \"marker\"\nname = \"chorus\"\n";
    let minimal: EventTransition = toml::from_str(table).unwrap();
    assert_eq!(
        transitions_text(std::slice::from_ref(&minimal)).unwrap(),
        "jump -> marker chorus"
    );
    assert_eq!(
        parse_transitions("jump -> marker chorus", &[]).unwrap(),
        [minimal]
    );

    let full = [
        "a -> marker chorus, offset=0.5, at=next_bar, from=verse, when=mode 0.5..1, when=my mood 0..0.25, automatic, fade=0.25 s_curve, late=keep_deadline, via=sting, bridge=0.75",
        "b -> region verse, offset=0.125, at=next_beat_multiple 3",
        "c -> event other, marker=in, sync=next_cue out, offset=0.25",
        "d -> event other, sync=exit_cue, fade=0 linear",
    ]
    .join("\n");
    let parsed = parse_transitions(&full, &[]).unwrap();
    assert_eq!(transitions_text(&parsed).unwrap(), full);
    assert_eq!(parsed[0].conditions[1].parameter, "my mood");
    assert_eq!(parsed[0].late_policy, TransitionLatePolicy::KeepDeadline);
    assert_eq!(parsed[0].bridge_seconds, Some(0.75));
    assert!(matches!(
        &parsed[2].destination,
        TransitionDestination::Event { marker: Some(marker), .. } if marker == "in"
    ));

    for refused in [
        "a marker chorus",
        "a -> nowhere chorus",
        "a -> marker chorus, soon",
        "a -> marker chorus, sync=exit_cue",
        "a -> marker chorus, late=never",
        "a -> marker chorus, when=mode",
        "a -> marker chorus, at=soon",
    ] {
        assert!(parse_transitions(refused, &[]).is_err(), "{refused}");
    }
}

fn with_bridge(name: &str) -> EventTransition {
    let mut transition = parse_transitions(&format!("{name} -> marker chorus"), &[])
        .unwrap()
        .remove(0);
    transition.instrument = Some(EventLayer {
        clip: "sting".to_owned(),
        volume: 0.25,
        ..Default::default()
    });
    transition
}

#[test]
fn a_bridge_clip_keeps_the_layer_settings_its_row_does_not_show() {
    let previous = [with_bridge("a"), with_bridge("b")];
    let volume = |transition: &EventTransition| transition.instrument.as_ref().unwrap().volume;

    // Rewritten and reordered, each keeps its own.
    let rows = "b -> marker chorus, via=other\na -> marker chorus, via=sting";
    let parsed = parse_transitions(rows, &previous).unwrap();
    assert_eq!(parsed[0].instrument.as_ref().unwrap().clip, "other");
    assert_eq!(volume(&parsed[0]), 0.25);

    // Renamed in place, it is the same transition.
    let parsed = parse_transitions("c -> marker chorus, via=sting", &previous[..1]).unwrap();
    assert_eq!(volume(&parsed[0]), 0.25);

    // A new row beside the one still named takes nothing from it.
    let rows = "n -> marker chorus, via=sting\na -> marker chorus, via=sting";
    let parsed = parse_transitions(rows, &previous[..1]).unwrap();
    assert_eq!(volume(&parsed[0]), 1.0);
    assert_eq!(volume(&parsed[1]), 0.25);
}

#[test]
fn the_panels_touch_only_what_they_model() {
    let original = format!(
        "{}\n# The local grid.\n[timeline.tempo]\nbpm = 90.0\n\n[timeline.cues]\nentry_seconds = 0.5\n\n[[timeline.stingers.entries]]\ntrigger = \"hit\"\nevent = \"sting\"\n",
        event().trim_end()
    );
    let text = authored(&original, |event| {
        apply_text(event, MARKERS, "0.1 intro").unwrap();
        apply_text(event, REGIONS, "0..0.5 verse").unwrap();
        apply_text(event, LOOP, "0.1..0.2 groove").unwrap();
        apply_text(event, ACTIONS, "0.1 global cue=1").unwrap();
        apply_text(event, TEMPO, "0.5").unwrap();
        apply_text(event, TRANSPOSE, "3").unwrap();
        apply_click(event, HIGH_QUALITY).unwrap();
        apply_rows(event, "a -> marker intro, at=next_bar").unwrap();
    });
    assert!(text.contains("# Authored by hand.\n"), "{text}");
    assert!(text.contains("# The local grid.\n"), "{text}");
    let before: AudioEventDefinition = toml::from_str(&original).unwrap();
    let after: AudioEventDefinition = toml::from_str(&text).unwrap();
    assert_eq!(after.timeline.tempo, before.timeline.tempo);
    assert_eq!(after.timeline.cues, before.timeline.cues);
    assert_eq!(after.timeline.stingers, before.timeline.stingers);
    assert_eq!(after.instrument, before.instrument);
    assert_eq!(after.time_stretch.tempo, 0.5);
    assert_eq!(after.time_stretch.transpose_semitones, 3.0);
    assert_eq!(after.time_stretch.quality, TimeStretchQuality::HighQuality);
    assert_eq!(
        after.timeline.transitions[0].quantization,
        Quantization::NextBar
    );
}

#[test]
fn an_instrument_a_table_cannot_edit_stays_as_it_was() {
    let nested = Instrument::Nested {
        event: "other".to_owned(),
        parameters: Default::default(),
        inherit_parameters: false,
        inherit_bus: false,
    };
    let mut event = parse(&event());
    event.instrument = nested;
    let before = event.clone();
    for (id, text) in [
        (MARKERS, "0.1 a"),
        (LOOP, "0..1"),
        (REGIONS, "0..1"),
        (ACTIONS, "0 global a=1"),
    ] {
        assert!(apply_text(&mut event, id, text).is_err());
    }
    assert!(apply_click(&mut event, HIGH_QUALITY).is_err());
    assert!(apply_rows(&mut event, "a -> marker b").is_err());
    assert_eq!(event, before);

    // It still plays at a tempo, which is the one thing it can say.
    apply_text(&mut event, TEMPO, "2").unwrap();
    assert_eq!(event.time_stretch.tempo, 2.0);

    let mut snapshot = before.clone();
    snapshot.instrument = toml::from_str("type = \"snapshot\"\nsnapshot = \"quiet\"\n").unwrap();
    let unchanged = snapshot.clone();
    assert!(apply_text(&mut snapshot, TEMPO, "2").is_err());
    assert_eq!(snapshot, unchanged);
}

#[test]
fn rows_ignore_blank_lines() {
    assert_eq!(rows("  a \n\n b\n"), ["a", "b"]);
}

//! What the panels save, loaded into the engine the preview runs and read back
//! off its output. The DSP clock schedules these; the document only says what to.

use acacia_audio::{
    AudioEventDefinition, EventLayer, Instrument, ParameterDefinition, ParameterFlags,
    ParameterKind, SelectionMode, TransitionPhase,
};
use acacia_audio_device::{event::sequence::SequenceMode, event::sequence::SequenceSettings};
use acacia_editor_rs::CurveEditor;

use super::super::fields::{holds_voices, plays_own_clips, refusal};
use super::super::marker_strip::{MarkerDomain, marker_curve, write_points};
use super::super::timeline::{ACTIONS, LOOP, MARKERS, REGIONS, TEMPO, TRANSPOSE, apply_text};
use super::super::transitions::apply_rows;
use super::{Stage, authored, event_playing, parse};
use crate::document::curve_surface;

const CLIP_FRAMES: u32 = 32_000;
/// Where a trigger comes from in the tests that place one: a tenth of a second in.
const LEAD: usize = 4_800;

/// A stage with a clip and a document that plays it, after `edit`.
fn saved(edit: impl FnOnce(&mut AudioEventDefinition)) -> (Stage, String) {
    let stage = Stage::new();
    let clip = stage.ramp("segment", CLIP_FRAMES);
    let text = authored(&event_playing(&clip), edit);
    (stage, text)
}

fn global(name: &str) -> ParameterDefinition {
    ParameterDefinition {
        name: name.to_owned(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 10.0,
            default: 0.0,
        },
        flags: ParameterFlags::GLOBAL,
    }
}

/// The rows of a jump to a marker later than every boundary the tests wait for.
fn jump_to_chorus(event: &mut AudioEventDefinition, at: &str) {
    apply_text(event, MARKERS, "0.6 chorus\n0.1 intro").unwrap();
    apply_text(event, REGIONS, "0..0.5 verse").unwrap();
    let row = format!("to-chorus -> marker chorus, at={at}, from=verse, fade=0");
    apply_rows(event, &row).unwrap();
}

#[test]
fn a_saved_transition_lands_on_the_sample_its_quantization_names() {
    let cases = [
        ("next_half_beat", 120.0, 12_000),
        ("next_beat", 120.0, 24_000),
        ("next_beat", 240.0, 12_000),
        ("next_beat_multiple 2", 240.0, 24_000),
        ("next_bar", 480.0, 24_000),
    ];
    for (at, bpm, boundary) in cases {
        let (mut stage, text) = saved(|event| jump_to_chorus(event, at));
        assert!(text.starts_with("# Authored by hand.\n"), "{text}");
        stage.set_bpm(bpm);
        let id = stage.play(&text);
        stage.render(LEAD);
        stage
            .events()
            .trigger_transition(id, "to-chorus", None)
            .unwrap();
        stage.update();
        let status = stage.events().transition_status(id).unwrap().unwrap();
        assert_eq!(status.start_sample, Some(boundary as u64), "{at} at {bpm}");

        stage.render(boundary + 64 - LEAD);
        assert_eq!(stage.heard[boundary - 1], boundary as u32 - 1, "{at}");
        assert_eq!(stage.heard[boundary], 28_800, "{at}");
        assert_eq!(stage.first_jump(0), (boundary, 28_800), "{at}");
        // The marker's document index stays its identity, whatever order it fires in.
        assert_eq!(stage.markers[0], (1, LEAD as u64), "{at}");
    }
}

#[test]
fn a_marker_a_jump_lands_on_fires_on_the_boundary() {
    let (mut stage, text) = saved(|event| jump_to_chorus(event, "next_beat"));
    stage.set_bpm(240.0);
    let id = stage.play(&text);
    stage.render(LEAD);
    stage
        .events()
        .trigger_transition(id, "to-chorus", None)
        .unwrap();
    stage.update();
    stage.render(12_000 + 1_024 - LEAD);
    assert_eq!(stage.markers, [(1, LEAD as u64), (0, 12_000)]);
}

#[test]
fn a_saved_transition_fires_only_where_its_region_and_conditions_allow() {
    let eligible = |event: &mut AudioEventDefinition| {
        event.parameters.push(global("mode"));
        apply_text(event, MARKERS, "0.6 chorus").unwrap();
        apply_text(event, REGIONS, "0..0.25 verse").unwrap();
        apply_rows(
            event,
            "to-chorus -> marker chorus, at=next_bar, from=verse, when=mode 0.5..1, fade=0",
        )
        .unwrap();
    };

    // Inside its region, the condition decides.
    let (mut stage, text) = saved(eligible);
    let id = stage.play(&text);
    stage.render(1_000);
    let refused = stage
        .events()
        .trigger_transition(id, "to-chorus", None)
        .unwrap_err();
    assert!(refused.to_string().contains("do not match"), "{refused}");
    stage.events().set_global_parameter("mode", 0.75).unwrap();
    stage.update();
    stage
        .events()
        .trigger_transition(id, "to-chorus", None)
        .unwrap();

    // Past its region, nothing does.
    let (mut stage, text) = saved(eligible);
    let id = stage.play(&text);
    stage.events().set_global_parameter("mode", 0.75).unwrap();
    stage.update();
    stage.render(13_000);
    let refused = stage
        .events()
        .trigger_transition(id, "to-chorus", None)
        .unwrap_err();
    assert!(refused.to_string().contains("do not match"), "{refused}");
    stage.render(2_000);
    assert_eq!(stage.heard[14_999], 14_999);

    // An automatic row needs no trigger: entering its condition fires it.
    let (mut stage, text) = saved(|event| {
        event.parameters.push(global("mode"));
        apply_text(event, MARKERS, "0.6 chorus").unwrap();
        apply_rows(
            event,
            "to-chorus -> marker chorus, when=mode 0.5..1, automatic, fade=0",
        )
        .unwrap();
    });
    let _id = stage.play(&text);
    stage.render(1_024);
    assert_eq!(stage.heard[1_023], 1_023);
    stage.events().set_global_parameter("mode", 0.75).unwrap();
    stage.update();
    stage.render(512);
    assert_eq!(stage.first_jump(0).1, 28_800);
}

/// Every instrument, with what the runtime reads about each.
pub(super) fn every_instrument() -> Vec<Instrument> {
    let clips = || vec!["one".to_owned()];
    let continuous = Some(SequenceSettings {
        mode: SequenceMode::Continuous,
        ..Default::default()
    });
    let events = || vec!["other".to_owned()];
    let layer = |event: Option<&str>| EventLayer {
        clip: if event.is_some() { "" } else { "one" }.to_owned(),
        event: event.map(str::to_owned),
        ..Default::default()
    };
    let parse_instrument = |toml_text: &str| -> Instrument { toml::from_str(toml_text).unwrap() };
    vec![
        Instrument::Single {
            clip: "one".to_owned(),
        },
        Instrument::Programmer {
            name: "line".to_owned(),
        },
        Instrument::Layered {
            layers: vec![layer(None)],
        },
        Instrument::Layered {
            layers: vec![layer(Some("other"))],
        },
        Instrument::Multi {
            clips: clips(),
            selection: SelectionMode::Sequential,
            events: Vec::new(),
            sequence: None,
        },
        Instrument::Multi {
            clips: clips(),
            selection: SelectionMode::Sequential,
            events: Vec::new(),
            sequence: continuous,
        },
        Instrument::Multi {
            clips: Vec::new(),
            selection: SelectionMode::Random,
            events: events(),
            sequence: None,
        },
        Instrument::Scatterer {
            clips: clips(),
            interval_seconds: (0.1, 0.2),
            spread: 0.0,
            count: 1,
        },
        Instrument::Nested {
            event: "other".to_owned(),
            parameters: Default::default(),
            inherit_parameters: false,
            inherit_bus: false,
        },
        parse_instrument("type = \"snapshot\"\nsnapshot = \"quiet\"\n"),
        parse_instrument(
            "type = \"command\"\n[command]\ntype = \"set_global_parameter\"\nparameter = \"p\"\nvalue = 1.0\n",
        ),
    ]
}

#[test]
fn what_the_panels_refuse_is_what_the_runtime_refuses() {
    let base = parse(&event_playing("one"));
    for instrument in every_instrument() {
        let mut event = base.clone();
        event.instrument = instrument.clone();
        event.validate().unwrap();

        let mut marked = event.clone();
        marked.timeline.markers.push(acacia_audio::Marker {
            name: "chorus".to_owned(),
            position_seconds: 0.1,
        });
        let timeline_refused = marked.validate().is_err();
        assert_eq!(
            !holds_voices(&instrument),
            timeline_refused,
            "{instrument:?}"
        );
        assert_eq!(
            apply_text(&mut marked.clone(), MARKERS, "0.1 a").is_err(),
            timeline_refused,
            "{instrument:?}"
        );

        if holds_voices(&instrument) {
            let mut jumping = marked.clone();
            let row = "to-chorus -> marker chorus";
            let allowed = apply_rows(&mut jumping, row).is_ok();
            assert_eq!(allowed, plays_own_clips(&instrument), "{instrument:?}");
            if !allowed {
                assert_eq!(jumping, marked, "a refused row leaves the event as it was");
                jumping.timeline.transitions =
                    super::super::transition_rows::parse_transitions(row, &[]).unwrap();
            }
            assert_eq!(jumping.validate().is_ok(), allowed, "{instrument:?}");
        }
    }

    // A row can name what is not there yet; the note says so, as a save would.
    let mut event = base.clone();
    apply_rows(&mut event, "to-chorus -> marker chorus").unwrap();
    let said = refusal(&event);
    assert!(said.contains("timeline.transitions"), "{said}");
    assert!(event.validate().is_err());
    assert!(refusal(&base).is_empty());
}

#[test]
fn a_seek_lands_where_it_asked_once_its_fades_are_over() {
    let (mut stage, text) = saved(|event| {
        apply_text(event, MARKERS, "0.1 cue").unwrap();
    });
    let id = stage.play(&text);
    stage.render(6_000);
    stage.events().set_timeline_position(id, 0.05).unwrap();
    stage.update();
    stage.render(1_000);
    let (seek, _) = stage.first_jump(0);
    let last = stage.heard.len() - 1;
    let landed = last - (stage.heard[last] as usize - 2_400);
    assert!(landed >= seek, "landed at {landed} from {seek}");
    assert_eq!(stage.heard[landed + 256], 2_656);
}

#[test]
fn a_seek_back_rearms_the_markers_and_actions_it_passes_again() {
    let (mut stage, text) = saved(|event| {
        event.parameters.push(global("cue"));
        apply_text(event, MARKERS, "0.1 cue").unwrap();
        apply_text(event, ACTIONS, "0.1 global cue=1").unwrap();
    });
    let id = stage.play(&text);
    stage.render(6_000);
    assert_eq!(stage.markers, [(0, 4_800)]);
    assert_eq!(stage.events().global_parameter("cue"), Some(1.0));

    // Back across the marker: it fires where the clip reaches it again.
    stage.events().set_global_parameter("cue", 0.0).unwrap();
    stage.events().set_timeline_position(id, 0.05).unwrap();
    stage.update();
    stage.render(4_000);
    // A live seek fades out and back in, so the clip's own samples tell where it
    // landed once the fades are over.
    let (seek, _) = stage.first_jump(0);
    let again = stage
        .heard
        .iter()
        .rposition(|heard| *heard == 4_800)
        .expect("the clip reached the marker again");
    assert!(
        again - 2_400 >= seek,
        "landed at {} from {seek}",
        again - 2_400
    );
    assert_eq!(stage.heard[again - 1_000], 3_800);
    assert_eq!(stage.markers, [(0, 4_800), (0, again as u64)]);
    assert_eq!(stage.events().global_parameter("cue"), Some(1.0));

    // Forward over it: it does not fire.
    let fired = stage.markers.len();
    stage.events().set_timeline_position(id, 0.05).unwrap();
    stage.update();
    stage.render(256);
    stage.events().set_timeline_position(id, 0.2).unwrap();
    stage.update();
    stage.render(1_024);
    assert_eq!(stage.markers.len(), fired);

    // And back again: armed once more, though the last pass skipped it.
    stage.events().set_timeline_position(id, 0.05).unwrap();
    stage.update();
    stage.render(4_000);
    assert_eq!(stage.markers.len(), fired + 1);
}

#[test]
fn a_saved_loop_wraps_where_its_row_says_and_replays_what_lies_inside() {
    let (mut stage, text) = saved(|event| {
        event.parameters.push(global("cue"));
        apply_text(event, MARKERS, "0.15 mid").unwrap();
        apply_text(event, LOOP, "0.1..0.2").unwrap();
        apply_text(event, ACTIONS, "0.18 global cue=2\n0.12 global cue=1").unwrap();
    });
    stage.play(&text);
    stage.render(10_000);
    assert_eq!(stage.events().global_parameter("cue"), Some(2.0));
    stage.render(1_000);
    assert_eq!(stage.events().global_parameter("cue"), Some(1.0));
    stage.render(9_000);

    assert_eq!(stage.heard[9_599], 9_599);
    assert_eq!(stage.heard[9_600], 4_800);
    assert_eq!(stage.heard[14_399], 9_599);
    assert_eq!(stage.heard[14_400], 4_800);
    assert_eq!(stage.markers, [(0, 7_200), (0, 12_000), (0, 16_800)]);

    // The row moved: the same clip wraps at the new end, and nothing else moved.
    let (mut stage, text) = saved(|event| {
        apply_text(event, LOOP, "0.1..0.2").unwrap();
    });
    let moved = authored(&text, |event| {
        apply_text(event, LOOP, "0.1..0.15").unwrap();
    });
    stage.play(&moved);
    stage.render(8_000);
    assert_eq!(stage.heard[7_199], 7_199);
    assert_eq!(stage.heard[7_200], 4_800);

    // No row, no loop.
    let (mut stage, text) = saved(|event| {
        apply_text(event, LOOP, "0.1..0.2").unwrap();
    });
    let plain = authored(&text, |event| apply_text(event, LOOP, " ").unwrap());
    assert!(!plain.contains("loop_region"), "{plain}");
    stage.play(&plain);
    stage.render(12_000);
    assert_eq!(stage.heard[11_999], 11_999);
}

#[test]
fn a_tempo_change_moves_the_boundary_a_saved_row_waits_for() {
    let (mut stage, text) = saved(|event| jump_to_chorus(event, "next_beat"));
    let id = stage.play(&text);
    stage.render(LEAD);
    stage.set_bpm(240.0);
    stage
        .events()
        .trigger_transition(id, "to-chorus", None)
        .unwrap();
    stage.update();
    let status = stage.events().transition_status(id).unwrap().unwrap();
    assert_eq!(status.start_sample, Some(14_400));
    stage.render(10_000);
    assert_eq!(stage.first_jump(0), (14_400, 28_800));
}

#[test]
fn a_saved_playback_tempo_moves_the_markers_it_plays_past() {
    let marker_at = |field: &str, value: &str| {
        let (mut stage, text) = saved(|event| {
            apply_text(event, MARKERS, "0.1 cue").unwrap();
            apply_text(event, field, value).unwrap();
        });
        stage.play(&text);
        stage.render(12_000);
        assert_eq!(stage.markers.len(), 1, "{field} {value}");
        stage.markers[0].1 as f64
    };
    for (field, value, expected) in [
        (TEMPO, "1", 4_800.0),
        (TEMPO, "0.5", 9_600.0),
        (TEMPO, "2", 2_400.0),
        (TRANSPOSE, "12", 4_800.0),
    ] {
        let at = marker_at(field, value);
        assert!((at - expected).abs() <= 2.0, "{field} {value}: {at}");
    }
}

#[test]
fn a_cancelled_drag_leaves_the_engine_where_a_finished_one_moves_it() {
    let place = |event: &mut AudioEventDefinition| apply_text(event, MARKERS, "0.1 cue").unwrap();
    let (mut stage, text) = saved(place);
    let event = parse(&text);
    let (domain, points) = marker_curve(&event).unwrap();
    let mut editor: CurveEditor<MarkerDomain> =
        CurveEditor::new(curve_surface::<MarkerDomain>().unwrap(), domain, points).unwrap();

    // The lane runs one second across 400 pixels, so 40 is a tenth.
    assert!(editor.press_point(0, [40.0, 24.0]));
    assert!(editor.drag_to([80.0, 24.0]));
    assert!(editor.cancel());
    assert_eq!(
        editor.points()[0].x,
        f64::from(event.timeline.markers[0].position_seconds)
    );
    assert!(
        editor.release().is_none(),
        "a cancelled drag writes nothing"
    );
    stage.play(&text);
    stage.render(6_000);
    assert_eq!(stage.markers, [(0, 4_800)]);

    assert!(editor.press_point(0, [40.0, 24.0]));
    assert!(editor.drag_to([80.0, 24.0]));
    let edit = editor.release().expect("the drag moved the marker");
    let (mut stage, moved) = saved(|event| {
        place(event);
        write_points(event, &edit.previous, &edit.points).unwrap();
    });
    assert_eq!(parse(&moved).timeline.markers[0].name, "cue");
    stage.play(&moved);
    stage.render(10_000);
    assert_eq!(stage.markers, [(0, 9_600)]);
}

#[test]
fn a_refused_row_changes_nothing_and_a_cancelled_transition_plays_on() {
    let (mut stage, text) = saved(|event| jump_to_chorus(event, "next_beat"));
    for (field, row) in [
        (MARKERS, "soon"),
        (REGIONS, "0.1 verse"),
        (LOOP, "a..b"),
        (ACTIONS, "0.1 hum"),
        (TEMPO, "brisk"),
    ] {
        let same = authored(&text, |event| {
            assert!(apply_text(event, field, row).is_err(), "{field}: {row}");
        });
        assert_eq!(same, text, "{field}");
    }
    let same = authored(&text, |event| {
        assert!(apply_rows(event, "to-chorus goes somewhere").is_err());
    });
    assert_eq!(same, text);

    let id = stage.play(&text);
    stage.render(LEAD);
    stage
        .events()
        .trigger_transition(id, "to-chorus", None)
        .unwrap();
    stage.update();
    assert!(stage.events().cancel_transition(id).unwrap());
    stage.update();
    let status = stage.events().transition_status(id).unwrap().unwrap();
    assert_eq!(status.phase, TransitionPhase::Cancelled);
    stage.render(20_000);
    assert_eq!(stage.heard[24_000], 24_000, "the jump was called off");
    assert_eq!(stage.markers, [(1, 4_800)]);
}

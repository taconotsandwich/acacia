//! A saved rule heard firing at its sync point, in the engine the preview runs:
//! each kind of move the panel names, read off the samples it rendered.

use std::sync::Arc;

use acacia_audio::{AudioBankAsset, AudioState};
use acacia_script_rs::editor::AssetId;

use super::super::super::matrix::order::answer;
use super::super::super::matrix::{DEFAULT, RULES};
use super::super::super::segment::{EXIT, apply_text as segment_text};
use super::super::super::timeline::{MARKERS, apply_text as timeline_text};
use super::super::{Stage, authored, event_playing, parse};
use super::{BRIDGE, GRASS, STONE, labels, switch_of, text_of, typed};

const CLIP_FRAMES: u32 = 32_000;
/// At 480 beats a minute, in samples.
const BEAT: usize = 6_000;
const BAR: usize = 24_000;
/// Where the tests move the label: inside the first beat.
const LEAD: usize = 1_000;

const WEIGHT: &str = "[[parameters]]\nname = \"weight\"\n\n[parameters.kind]\ntype = \"continuous\"\nmin = 0.0\nmax = 1.0\ndefault = 0.0\n\n[instrument]\n";

fn in_bank(stage: &Stage, name: &str, text: &str) -> String {
    let bank = stage.bank;
    stage
        .app
        .world
        .resource::<AudioState>()
        .banks()
        .insert(
            bank,
            name,
            AudioBankAsset::Event(AssetId::new(), Arc::new(parse(text))),
        )
        .unwrap();
    format!("bank:{}/{name}", bank.0)
}

/// Play `saved`, with its project references in the stage's bank, and move the
/// label from grass to `label` a little way into the first beat.
fn moved_to(label: &str, saved: &str) -> Stage {
    let mut stage = Stage::new();
    let clip = stage.ramp("segment", CLIP_FRAMES);
    // The switch's `child` overrides this parameter on whatever it starts.
    let plain = event_playing(&clip).replace("[instrument]\n", WEIGHT);
    let marked = authored(&plain, |event| {
        timeline_text(event, MARKERS, "0.1 mid").unwrap();
    });
    let short = authored(&plain, |event| {
        segment_text(event, EXIT, "0.125").unwrap();
    });
    let playable = saved
        .replace(GRASS, &in_bank(&stage, "grass", &plain))
        .replace(STONE, &in_bank(&stage, "stone", &marked))
        .replace(BRIDGE, &in_bank(&stage, "bridge", &short));
    stage.set_bpm(480.0);
    let id = stage.play(&playable);
    stage.render(LEAD);
    stage
        .events()
        .set_parameter_label(id, "surface", label)
        .unwrap();
    stage.update();
    stage.render(BAR + 4_000 - LEAD);
    stage
}

#[test]
fn a_saved_rule_fires_at_its_own_sync_point_and_a_losing_rules_never_does() {
    let cases = [
        // Both labels win over Any to Any, listed before or after.
        (
            "Any -> Any, sync=next_bar\ngrass -> stone, sync=next_beat",
            BEAT,
        ),
        (
            "grass -> stone, sync=next_bar\nAny -> Any, sync=next_beat",
            BAR,
        ),
        // Either label wins over Any to Any.
        (
            "Any -> Any, sync=next_beat\nAny -> stone, sync=next_bar",
            BAR,
        ),
        (
            "Any -> Any, sync=next_beat\ngrass -> Any, sync=next_bar",
            BAR,
        ),
        // A named source and a named destination tie: the first listed wins.
        (
            "Any -> stone, sync=next_beat\ngrass -> Any, sync=next_bar",
            BEAT,
        ),
        (
            "grass -> Any, sync=next_bar\nAny -> stone, sync=next_beat",
            BAR,
        ),
        // A rule for another move does not apply.
        (
            "stone -> grass, sync=next_bar\nAny -> Any, sync=next_beat",
            BEAT,
        ),
    ];
    for (rows, boundary) in cases {
        let saved = typed(&text_of(RULES, rows));
        let switch = switch_of(&parse(&saved)).clone();
        let stage = moved_to("stone", &saved);
        assert_eq!(stage.first_jump(LEAD), (boundary, 0), "{rows}");
        assert_eq!(stage.heard[boundary - 1], boundary as u32 - 1, "{rows}");
        assert_eq!(stage.heard[boundary + 64], 64, "{rows}");
        // The panel names the rule the engine was just heard following.
        let winner = switch.rule_for(Some("grass"), Some("stone")).unwrap();
        let said = answer(&labels(), &switch, "grass", "stone");
        assert!(said.contains(&format!("Rule {}:", winner + 1)), "{said}");
    }
}

#[test]
fn with_no_rule_the_saved_music_moves_at_once() {
    let saved = typed(&text_of(RULES, "stone -> grass, sync=next_bar"));
    let stage = moved_to("stone", &saved);
    let (sample, frame) = stage.first_jump(LEAD - 1);
    assert!((LEAD..LEAD + 1024).contains(&sample), "{sample}");
    assert_eq!(frame, 0);
    assert!(!(sample..BEAT).any(|at| stage.heard[at] != (at - sample) as u32));
}

#[test]
fn only_any_matches_the_default_event_on_the_engine_too() {
    let rows =
        "grass -> stone, sync=next_bar\nAny -> stone, sync=next_bar\ngrass -> Any, sync=next_beat";
    let mut pending = text_of(RULES, rows);
    pending.insert(DEFAULT.to_owned(), STONE.to_owned());
    let stage = moved_to("nothing", &typed(&pending));
    assert_eq!(stage.first_jump(LEAD), (BEAT, 0));

    // Without one for `Any` to match, the move has no rule.
    let mut pending = text_of(RULES, "grass -> stone, sync=next_bar");
    pending.insert(DEFAULT.to_owned(), STONE.to_owned());
    let stage = moved_to("nothing", &typed(&pending));
    let (sample, _) = stage.first_jump(LEAD - 1);
    assert!((LEAD..LEAD + 1024).contains(&sample), "{sample}");
}

#[test]
fn with_nothing_to_play_the_segment_retires_at_once_whatever_the_rules_sync() {
    let rows = "grass -> Any, sync=next_bar";
    let stage = moved_to("nothing", &typed(&text_of(RULES, rows)));
    let silent = LEAD + 1024;
    assert!(stage.heard[..LEAD].iter().any(|frame| *frame > 0));
    assert!(
        stage.heard[silent..].iter().all(|frame| *frame == 0),
        "the retired segment is gone before the bar"
    );
}

#[test]
fn a_saved_rule_enters_at_its_marker_and_crosses_by_its_fades() {
    let marked = typed(&text_of(
        RULES,
        "grass -> stone, sync=next_beat, marker=mid",
    ));
    let stage = moved_to("stone", &marked);
    assert_eq!(stage.heard[BEAT - 1], BEAT as u32 - 1);
    // A live seek settles over 96 frames: then the marker's frame is what plays.
    assert_eq!(stage.heard[BEAT + 200], 4_800 + 200);

    let faded = typed(&text_of(
        RULES,
        "grass -> stone, sync=next_beat, fade_out=0.01 linear, fade_in=0.01 linear",
    ));
    let stage = moved_to("stone", &faded);
    assert_eq!(stage.heard[BEAT - 1], BEAT as u32 - 1);
    // Halfway through 480 samples, each of the two is at half.
    let halfway = f64::from(stage.heard[BEAT + 240]);
    let expected = 0.5 * (BEAT + 240) as f64 + 0.5 * 240.0;
    assert!(
        (halfway - expected).abs() < 64.0,
        "{halfway} near {expected}"
    );
    assert_eq!(stage.heard[BEAT + 600], 600, "the destination alone");
}

#[test]
fn a_saved_rule_plays_its_bridge_from_the_sync_point_to_the_bridges_exit() {
    let rows = format!("grass -> stone, sync=next_beat, bridge={BRIDGE}");
    let stage = moved_to("stone", &typed(&text_of(RULES, &rows)));
    assert_eq!(stage.first_jump(LEAD), (BEAT, 0));
    // The bridge's exit cue is an eighth of a second in.
    let exit = BEAT + 6_000;
    assert_eq!(stage.first_jump(BEAT), (exit, 0));
    assert_eq!(stage.heard[exit - 1], 5_999);
}

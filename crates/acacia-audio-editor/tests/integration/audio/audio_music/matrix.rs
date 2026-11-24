//! The transition matrix in the real editor: rows typed into the panel, what it
//! refuses, the runtime's answer for a chosen pair, and the very file it saved
//! played in a real engine, heard moving at the rule's sync point.

use acacia_audio_device::event::music_switch::{MusicRuleMatch, MusicTransitionRule};
use acacia_audio_device::event::stinger::MusicSync;
use acacia_audio_editor::audio::{Fade, FadeShape, Instrument};

use super::stage::Stage;
use crate::audio_authoring::audio_event::stage::parse;
use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::managed_session_turn;

const STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const SAVE: &str = "audio-doc-save";
const UNDO: &str = "audio-doc-undo";
const CLOSE: &str = "audio-doc-close";
const PARAMETER: &str = "matrix-parameter";
const CASES: &str = "matrix-cases";
const RULES: &str = "matrix-rules";
const FROM: &str = "matrix-from";
const TO: &str = "matrix-to";
const ANSWER: &str = "matrix-answer";
const NOTE: &str = "matrix-note";
const MAKE: &str = "matrix-make";
const CHILD_PARAMETERS: &str = "matrix-child-parameters";

const HIT_PATH: &str = "assets/audio/hit.acaciadata";
const HIT: &str = "project://assets/audio/hit.acaciadata";
const PLAIN_PATH: &str = "assets/audio/plain.acaciadata";
const PLAIN: &str = "project://assets/audio/plain.acaciadata";
const WET: &str = "Wet, slick grass";
const GRASS: &str = "project://assets/audio/combat.acaciadata";
const STONE: &str = "project://assets/audio/brick.acaciadata";
const BRIDGE: &str = "project://assets/audio/speech.acaciadata";
const SEED: &str = r#"# The score.
type = "acacia.audio.audioevent"
name = "score"
bus = "Master"
priority = 128
max_instances = 32
stealing = "oldest"

[[parameters]]
name = "surface"

[parameters.kind]
type = "labeled"
labels = ["Wet, slick grass", "stone", "water", "nothing"]
default = 0

[instrument]
type = "music_switch"
parameter = "surface"

[[instrument.cases]]
label = "Wet, slick grass"
event = "project://assets/audio/combat.acaciadata"

[[instrument.cases]]
label = "stone"
event = "project://assets/audio/brick.acaciadata"

[[instrument.cases]]
label = "water"
event = "project://assets/audio/speech.acaciadata"

[[instrument.stingers.entries]]
trigger = "hit"
event = "project://assets/audio/hit.acaciadata"
dont_repeat_seconds = 0.5

[instrument.stingers.entries.sync]
type = "next_beat"
"#;
const ROWS: &str = "Any -> Any, sync=next_bar\n\"Wet, slick grass\" -> stone, sync=next_beat\nAny -> stone, sync=next_bar\nwater -> Any, sync=exit_cue, fade_out=0.25 s_curve, fade_in=0.5 ease_out, bridge=project://assets/audio/speech.acaciadata, marker=mid";
const SINGLE: &str = "# One step.\ntype = \"acacia.audio.audioevent\"\nname = \"step\"\nbus = \"Master\"\npriority = 128\nmax_instances = 32\nstealing = \"oldest\"\n\n[[parameters]]\nname = \"surface\"\n\n[parameters.kind]\ntype = \"labeled\"\nlabels = [\"grass\", \"stone\"]\ndefault = 0\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";

/// The window, holding the event the seed's stinger plays.
fn window() -> Documents {
    Documents::package_window(AUDIO_WINDOW, |session| {
        let (result, _) = session.write_asset_bytes(HIT_PATH, SINGLE.as_bytes(), "Add document");
        assert!(result.is_success(), "{HIT_PATH}: {result:?}");
    })
}

/// At 480 beats a minute, in samples at 48 kHz.
const BEAT: usize = 6_000;
const BAR: usize = 24_000;
/// Where the label moves: inside the first beat.
const LEAD: usize = 1_000;
const BLOCK: usize = 256;
const CLIP_FRAMES: u32 = 32_000;

fn rules_of(text: &str) -> Vec<MusicTransitionRule> {
    match parse(text).instrument {
        Instrument::MusicSwitch(switch) => switch.rules,
        other => panic!("{other:?} is not a music switch"),
    }
}

fn case(label: &str) -> MusicRuleMatch {
    MusicRuleMatch::Case {
        label: label.to_owned(),
    }
}

fn typed_rules(first: &str, second: &str) -> Vec<MusicTransitionRule> {
    let plain = |from, to, sync| MusicTransitionRule {
        from,
        to,
        sync,
        fade_out: Fade::NONE,
        fade_in: Fade::NONE,
        bridge: None,
        destination_marker: None,
    };
    vec![
        plain(MusicRuleMatch::Any, MusicRuleMatch::Any, MusicSync::NextBar),
        plain(case(first), case(second), MusicSync::NextBeat),
        plain(MusicRuleMatch::Any, case(second), MusicSync::NextBar),
        MusicTransitionRule {
            fade_out: Fade {
                seconds: 0.25,
                shape: FadeShape::SCurve,
            },
            fade_in: Fade {
                seconds: 0.5,
                shape: FadeShape::EaseOut,
            },
            bridge: Some(BRIDGE.to_owned()),
            destination_marker: Some("mid".to_owned()),
            ..plain(case("water"), MusicRuleMatch::Any, MusicSync::ExitCue)
        },
    ]
}

/// The clip frame heard at each sample when the file `saved` plays in an engine
/// of the preview's making, on no device, and its label moves to `label` a little
/// way into the first beat. Only the references change: to the same event in a
/// bank, each playing a ramp, because a project file here is no music.
fn heard_moving_to(saved: &str, label: &str) -> Vec<u32> {
    let mut stage = Stage::new();
    let clip = stage.clip("segment", CLIP_FRAMES);
    let segment = SINGLE.replace("project://assets/step.wav", &clip);
    let mut playable = saved.to_owned();
    for (name, reference) in [("grass", GRASS), ("stone", STONE), ("bridge", BRIDGE)] {
        playable = playable.replace(reference, &stage.event(name, &segment));
    }
    stage.set_bpm(480.0);
    let id = stage.play(&playable);
    while stage.heard.len() < BAR + 4_000 {
        if stage.heard.len() == LEAD.next_multiple_of(BLOCK) {
            stage
                .events()
                .set_parameter_label(id, "surface", label)
                .unwrap();
            stage.update();
        }
        stage.render(BLOCK);
    }
    stage.heard
}

/// The sample where playback stopped following the clip, and where it went.
fn first_jump(heard: &[u32]) -> (usize, u32) {
    (LEAD + 1..heard.len())
        .find(|sample| heard[*sample] != heard[*sample - 1] + 1)
        .map(|sample| (sample, heard[sample]))
        .expect("playback followed the clip")
}

#[test]
fn a_rule_typed_here_saves_reopens_and_fires_in_an_engine_at_its_sync_point() {
    let _turn = managed_session_turn();
    let mut editor = window();
    editor.write_outside(EVENT_PATH, SEED);
    editor.open_asset(EVENT_PATH);
    editor.open_panel(RULES);
    let table = format!("{WET} = {GRASS}\nstone = {STONE}\nwater = {BRIDGE}");
    editor.settle("the panel shows the switch", |editor| {
        editor.shown(PARAMETER) == "surface" && editor.shown(CASES) == table
    });

    // With no rules, the runtime moves at once, and the panel says so.
    editor.type_into(FROM, WET);
    editor.type_into(TO, "stone");
    editor.settle("the pair has its answer", |editor| {
        editor.shown(ANSWER)
            == "From Wet, slick grass to stone:\nNo rule applies: the music moves at once with no fades."
    });

    // A second rule for one move is the runtime's to refuse: nothing is written.
    let doubled = "\"Wet, slick grass\" -> stone\n\"Wet, slick grass\" -> stone, sync=next_bar";
    editor.type_into(RULES, doubled);
    editor.settle_diagnostic("another rule already covers this from and to");
    assert_eq!(editor.shown(STATUS), "Saved");
    assert_eq!(editor.disk(EVENT_PATH), SEED);

    editor.type_into(RULES, ROWS);
    editor.settle_status("Unsaved changes");
    editor.settle("the refusal clears", |editor| {
        editor.shown(DIAGNOSTICS).is_empty()
    });
    assert_eq!(editor.disk(EVENT_PATH), SEED);

    // The runtime's order: both labels first, then the list among equals.
    editor.settle("the rule naming both labels answers", |editor| {
        editor.shown(ANSWER)
            == "From Wet, slick grass to stone:\nRule 2: \"Wet, slick grass\" -> stone, sync=next_beat\nIt names both labels, which goes first.\nPassed over: rule 3, rule 1.\nIt moves at the next beat, with no fades."
    });
    editor.type_into(FROM, "water");
    editor.settle("a tie goes to the list", |editor| {
        let answer = editor.shown(ANSWER);
        answer.contains("Rule 3: Any -> stone, sync=next_bar")
            && answer.contains("Rule 4 ranks the same; the earlier in the list wins.")
    });
    // The default event has no label: only `Any` matches it.
    editor.type_into(FROM, "stone");
    editor.type_into(TO, "nothing");
    editor.settle("Any to Any answers for what has no case", |editor| {
        let answer = editor.shown(ANSWER);
        answer.contains("Rule 1: Any -> Any, sync=next_bar")
            && answer.contains("No rule names either label, so Any to Any applies.")
            && answer.contains("Nothing plays on the to side")
    });

    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with("# The score.\n"), "{saved}");
    assert_eq!(rules_of(&saved), typed_rules(WET, "stone"));
    // What belongs to the stinger lane stays as it came.
    for part in [
        "trigger = \"hit\"",
        "event = \"project://assets/audio/hit.acaciadata\"",
        "dont_repeat_seconds = 0.5",
    ] {
        assert!(saved.contains(part), "{part} in {saved}");
    }

    editor.click(CLOSE);
    editor.settle("the document closes", |editor| {
        editor.shown(STATUS).is_empty()
    });
    editor.open_asset(EVENT_PATH);
    editor.open_panel(RULES);
    editor.settle("the rows come back as typed", |editor| {
        editor.shown(RULES) == ROWS
    });
    assert_eq!(editor.disk(EVENT_PATH), saved);

    // The file this window wrote, in a real engine: the winner's next beat, not
    // the next bar of the two rules it beat.
    let heard = heard_moving_to(&saved, "stone");
    assert_eq!(first_jump(&heard), (BEAT, 0));
    assert_eq!(heard[BEAT - 1], BEAT as u32 - 1);
    assert_eq!(heard[BEAT + 64], 64);
    // Any to Any answers the move no other rule names, at its own bar.
    let heard = heard_moving_to(&saved, "water");
    assert_eq!(first_jump(&heard), (BAR, 0));
    editor.stop();
}

#[test]
fn a_renamed_label_follows_into_the_cases_and_every_rule_naming_it() {
    let _turn = managed_session_turn();
    let mut editor = window();
    editor.write_outside(EVENT_PATH, SEED);
    editor.open_asset(EVENT_PATH);
    editor.open_panel(RULES);
    editor.type_into(RULES, ROWS);
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);

    editor.type_into("matrix-rename-from", WET);
    editor.type_into("matrix-rename-to", "moss");
    editor.click("matrix-rename");
    let renamed = ROWS.replace("\"Wet, slick grass\"", "moss");
    editor.settle("the rows follow the rename", |editor| {
        editor.shown(RULES) == renamed && editor.shown(CASES).starts_with("moss = ")
    });
    editor.settle_status("Unsaved changes");
    assert_eq!(editor.disk(EVENT_PATH), saved);
    editor.click(UNDO);
    editor.settle("one undo takes it all back", |editor| {
        editor.shown(RULES) == ROWS && editor.shown(CASES).starts_with("Wet, slick grass = ")
    });

    // A respelling on the Parameters panel carries the switch over it the same way.
    editor.open_panel("sync-parameter-name");
    editor.type_into("sync-parameter-name", "surface");
    editor.settle("the form reads the parameter", |editor| {
        editor.shown("sync-parameter-labels").contains("stone")
    });
    editor.type_into("sync-parameter-labels", "moss\ngranite\nwater\nnothing");
    editor.type_into("sync-parameter-default", "moss");
    editor.click("sync-parameter-set");
    editor.settle("the list reads the new labels", |editor| {
        editor
            .shown("sync-parameter-list")
            .contains("surface: labeled")
    });
    editor.open_panel(RULES);
    let respelled = renamed.replace("stone", "granite");
    editor.settle("the rules read the new labels", |editor| {
        editor.shown(RULES) == respelled
    });
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(!saved.contains("Wet, slick grass"), "{saved}");
    assert!(!saved.contains("\"stone\""), "{saved}");
    assert_eq!(rules_of(&saved), typed_rules("moss", "granite"));

    // Under its new names the rule still fires as authored.
    assert_eq!(first_jump(&heard_moving_to(&saved, "granite")), (BEAT, 0));
    editor.stop();
}

#[test]
fn a_music_switch_is_made_here_and_saves_once_it_has_its_cases() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.write_outside(EVENT_PATH, SINGLE);
    editor.open_asset(EVENT_PATH);
    editor.open_panel(MAKE);
    editor.settle("the panel offers to make one", |editor| {
        editor.shown(NOTE).contains("Make it a Music Switch")
    });
    editor.click(MAKE);
    editor.settle_status("Unsaved changes");
    editor.settle("the first labeled parameter is taken", |editor| {
        editor.shown(PARAMETER) == "surface"
    });
    editor.settle("the note says what it lacks", |editor| {
        editor.shown(NOTE).contains("cases")
    });
    assert_eq!(editor.disk(EVENT_PATH), SINGLE);

    // Not playable yet, so not saved.
    editor.click(SAVE);
    editor.settle_diagnostic("cases");
    assert_eq!(editor.disk(EVENT_PATH), SINGLE);

    editor.type_into(CASES, &format!("grass = {GRASS}\nstone = {STONE}"));
    editor.type_into(RULES, "grass -> stone, sync=next_beat");
    editor.settle("the note clears", |editor| editor.shown(NOTE).is_empty());
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with("# One step.\n"), "{saved}");
    assert!(saved.contains("type = \"music_switch\""), "{saved}");
    assert!(!saved.contains("clip ="), "{saved}");
    assert_eq!(first_jump(&heard_moving_to(&saved, "stone")), (BEAT, 0));
    editor.stop();
}

#[test]
fn an_override_a_segment_lacks_is_refused_with_its_reason_until_every_segment_takes_it() {
    let _turn = managed_session_turn();
    let plain = SINGLE.replace(
        "[[parameters]]\nname = \"surface\"\n\n[parameters.kind]\ntype = \"labeled\"\nlabels = [\"grass\", \"stone\"]\ndefault = 0\n\n",
        "",
    );
    assert!(!plain.contains("surface"), "{plain}");
    let mut editor = Documents::package_window(AUDIO_WINDOW, |session| {
        for (path, text) in [(HIT_PATH, SINGLE), (PLAIN_PATH, plain.as_str())] {
            let (result, _) = session.write_asset_bytes(path, text.as_bytes(), "Add document");
            assert!(result.is_success(), "{path}: {result:?}");
        }
    });
    let seed = SEED
        .replace(GRASS, HIT)
        .replace(STONE, HIT)
        .replace(BRIDGE, PLAIN);
    editor.write_outside(EVENT_PATH, &seed);
    editor.open_asset(EVENT_PATH);
    editor.open_panel(CHILD_PARAMETERS);
    editor.settle("the panel shows the switch", |editor| {
        editor.shown(PARAMETER) == "surface"
    });

    editor.type_into(CHILD_PARAMETERS, "surface=1");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_diagnostic(&format!("{PLAIN} cannot take the override 'surface'"));
    editor.settle_diagnostic("unknown event parameter override");
    assert_eq!(editor.shown(STATUS), "Unsaved changes");
    assert_eq!(editor.disk(EVENT_PATH), seed);

    // Once every segment has the parameter, the same override saves.
    editor.type_into(
        CASES,
        &format!("{WET} = {HIT}\nstone = {HIT}\nwater = {HIT}"),
    );
    editor.settle("the refusal clears", |editor| {
        editor.shown(DIAGNOSTICS).is_empty()
    });
    editor.click(SAVE);
    editor.settle_status("Saved");
    assert!(editor.shown(DIAGNOSTICS).is_empty());
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.contains("surface = 1"), "{saved}");
    editor.stop();
}

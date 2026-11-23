//! The stinger table as it saves and as it fires: rows against the document they
//! save, and that document in the engine that plays it.

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_audio::{AudioBankAsset, AudioEventDefinition, AudioState, Instrument};
use acacia_audio_device::{
    event::stinger::MusicSync, event::stinger::Stinger, event::stinger::StingerTable,
};
use acacia_script_rs::editor::AssetId;

use super::super::fields::holds_voices;
use super::super::segment::{EXIT, apply_text as segment_text};
use super::super::stinger::{
    apply_rows, declared_triggers, held_table, rows_text, stinger_problems,
};
use super::super::timeline::{MARKERS, apply_text as timeline_text};
use super::schedule::every_instrument;
use super::{Stage, authored, event_playing, parse};
use crate::document::Diagnostic;
use crate::event::instrument_kind;

const MUSIC_FRAMES: u32 = 32_700;
const HIT_FRAMES: usize = 3_000;
const BPM: f64 = 480.0;
/// Where a stinger is posted: past the first beat line, before the next.
const POST: usize = 1_024;
const COMMENT: &str = "# The score, by hand.";
const ROOT_COMMENT: &str = "# The one segment.";
const RULE_COMMENT: &str = "# Across at the bar.";

const HEADER: &str = "type = \"acacia.audio.audioevent\"\nname = \"score\"\nbus = \"Master\"\npriority = 128\nmax_instances = 32\nstealing = \"oldest\"\n";

fn playlist(segment: &str) -> String {
    format!(
        "{COMMENT}\n{HEADER}\n[instrument]\ntype = \"playlist\"\n\n[instrument.root]\n{ROOT_COMMENT}\ntype = \"segment\"\nevent = \"{segment}\"\nloop_count = 0\n"
    )
}

fn music_switch(segment: &str) -> String {
    format!(
        "{COMMENT}\n{HEADER}\n[[parameters]]\nname = \"mood\"\nkind = {{ type = \"labeled\", labels = [\"calm\", \"tense\"], default = 0 }}\n\n[instrument]\ntype = \"music_switch\"\nparameter = \"mood\"\n\n[[instrument.cases]]\nlabel = \"calm\"\nevent = \"{segment}\"\n\n[[instrument.cases]]\nlabel = \"tense\"\nevent = \"{segment}\"\n\n[[instrument.rules]]\n{RULE_COMMENT}\nfrom = {{ type = \"any\" }}\nto = {{ type = \"any\" }}\nsync = {{ type = \"next_bar\" }}\n"
    )
}

fn switch() -> String {
    format!(
        "{HEADER}\n[[parameters]]\nname = \"surface\"\nkind = {{ type = \"labeled\", labels = [\"grass\"], default = 0 }}\n\n[instrument]\ntype = \"switch\"\nparameter = \"surface\"\n\n[[instrument.cases]]\nlabel = \"grass\"\nevent = \"grass\"\n"
    )
}

fn dialogue() -> String {
    format!(
        "{HEADER}\n[[parameters]]\nname = \"speaker\"\nkind = {{ type = \"labeled\", labels = [\"anyone\"], default = 0 }}\n\n[instrument]\ntype = \"dialogue\"\narguments = [\"speaker\"]\nentries = []\nfallback = \"line\"\n"
    )
}

fn stinger(trigger: &str, event: &str, sync: MusicSync, dont_repeat_seconds: f32) -> Stinger {
    Stinger {
        trigger: trigger.into(),
        event: event.into(),
        sync,
        dont_repeat_seconds,
    }
}

/// An event in the stage's bank, and the reference that names it.
fn bank_event(stage: &Stage, name: &str, text: &str) -> String {
    stage
        .app
        .world
        .resource::<AudioState>()
        .banks()
        .insert(
            stage.bank,
            name,
            AudioBankAsset::Event(AssetId::new(), Arc::new(parse(text))),
        )
        .unwrap();
    format!("bank:{}/{name}", stage.bank.0)
}

/// The short stinger, whose every sample holds its own frame.
fn hit_event(stage: &Stage) -> String {
    let clip = stage.ramp("hit-clip", HIT_FRAMES as u32);
    bank_event(stage, "hit", &event_playing(&clip))
}

/// Each sample holds the music's own frame, plus each stinger's frame while it sounds.
fn assert_heard(stage: &Stage, starts: &[usize]) {
    for (sample, heard) in stage.heard.iter().enumerate() {
        let layered: usize = starts
            .iter()
            .filter(|start| (**start..**start + HIT_FRAMES).contains(&sample))
            .map(|start| sample - start)
            .sum();
        assert_eq!(
            *heard as usize,
            sample + layered,
            "at sample {sample} with stingers at {starts:?}"
        );
    }
}

#[test]
fn rows_round_trip_through_the_saved_document() {
    let rows = "hit -> project://assets/hit.acaciadata\nriser -> project://assets/riser.acaciadata, sync=next_bar, dont_repeat=0.5\ndrop -> project://assets/drop.acaciadata, sync=next_cue big drop\nend -> project://assets/end.acaciadata, sync=exit_cue\nbeat -> project://assets/beat.acaciadata, sync=next_beat, dont_repeat=2";
    let source = event_playing("one");
    let saved = authored(&source, |event| apply_rows(event, rows).unwrap());
    assert!(saved.starts_with("# Authored by hand.\n"), "{saved}");

    let event = parse(&saved);
    let (field, table) = held_table(&event).unwrap();
    assert_eq!(field, "timeline.stingers");
    assert_eq!(
        table.entries,
        [
            stinger(
                "hit",
                "project://assets/hit.acaciadata",
                MusicSync::Immediate,
                0.0
            ),
            stinger(
                "riser",
                "project://assets/riser.acaciadata",
                MusicSync::NextBar,
                0.5
            ),
            stinger(
                "drop",
                "project://assets/drop.acaciadata",
                MusicSync::NextCue {
                    name: "big drop".into()
                },
                0.0
            ),
            stinger(
                "end",
                "project://assets/end.acaciadata",
                MusicSync::ExitCue,
                0.0
            ),
            stinger(
                "beat",
                "project://assets/beat.acaciadata",
                MusicSync::NextBeat,
                2.0
            ),
        ]
    );
    assert_eq!(rows_text(table), rows);

    // Typing back what reopening shows changes nothing in the file.
    let again = authored(&saved, |event| {
        apply_rows(event, &rows_text(&parse(&saved).timeline.stingers)).unwrap();
    });
    assert_eq!(again, saved);

    // An empty field empties the table, and nothing of it stays in the file.
    let cleared = authored(&saved, |event| apply_rows(event, " \n").unwrap());
    assert!(!cleared.contains("stingers"), "{cleared}");
    assert_eq!(parse(&cleared), parse(&source));
}

#[test]
fn the_defaults_stay_out_of_the_rows() {
    let table = StingerTable {
        entries: vec![stinger("hit", "one", MusicSync::Immediate, 0.0)],
    };
    assert_eq!(rows_text(&table), "hit -> one");
    let mut event = parse(&event_playing("one"));
    apply_rows(&mut event, "hit -> one, sync=immediate, dont_repeat=0").unwrap();
    assert_eq!(event.timeline.stingers, table);
}

#[test]
fn the_panel_edits_the_table_the_runtime_reads_on_each_instrument() {
    let base = parse(&event_playing("one"));
    let mut events: Vec<AudioEventDefinition> = every_instrument()
        .into_iter()
        .map(|instrument| AudioEventDefinition {
            instrument,
            ..base.clone()
        })
        .collect();
    // The list above stops short of the instruments that need parameters or children.
    for document in [playlist("a"), music_switch("a"), switch(), dialogue()] {
        events.push(parse(&document));
    }
    let row = stinger("hit", "one", MusicSync::NextBar, 0.0);
    let held = StingerTable {
        entries: vec![row.clone()],
    };
    let mut seen = BTreeSet::new();
    for event in events {
        let kind = instrument_kind(&event.instrument);
        seen.insert(kind);
        // A table on the timeline is what the runtime accepts or refuses.
        let mut timed = event.clone();
        timed.timeline.stingers = held.clone();
        assert_eq!(
            timed.validate().is_ok(),
            holds_voices(&event.instrument),
            "{kind}"
        );

        let mut edited = event.clone();
        let applied = apply_rows(&mut edited, "hit -> one, sync=next_bar");
        match &edited.instrument {
            Instrument::Playlist(playlist) => {
                applied.unwrap();
                assert_eq!(playlist.stingers, held, "{kind}");
                assert!(edited.timeline.stingers.is_empty(), "{kind}");
                edited.validate().unwrap();
            }
            Instrument::MusicSwitch(music) => {
                applied.unwrap();
                assert_eq!(music.stingers, held, "{kind}");
                assert!(edited.timeline.stingers.is_empty(), "{kind}");
                edited.validate().unwrap();
            }
            instrument if holds_voices(instrument) => {
                applied.unwrap();
                assert_eq!(edited.timeline.stingers, held, "{kind}");
                assert_eq!(
                    held_table(&edited).unwrap().1.entries,
                    std::slice::from_ref(&row)
                );
            }
            _ => {
                let refused = applied.unwrap_err();
                assert_eq!(
                    refused.message,
                    format!("A {kind} instrument holds no stinger table."),
                );
                assert!(refused.is_error());
                assert_eq!(edited, event, "{kind}");
                assert!(held_table(&edited).is_err(), "{kind}");
            }
        }
    }
    for kind in [
        "single",
        "multi",
        "scatterer",
        "layered",
        "programmer",
        "playlist",
        "music_switch",
        "switch",
        "dialogue",
        "nested",
        "snapshot",
        "command",
    ] {
        assert!(seen.contains(kind), "{kind} was not tried");
    }
}

#[test]
fn only_the_table_changes_on_a_music_container() {
    for (document, comments) in [
        (playlist("a"), [COMMENT, ROOT_COMMENT]),
        (music_switch("a"), [COMMENT, RULE_COMMENT]),
    ] {
        let saved = authored(&document, |event| {
            apply_rows(event, "hit -> one, dont_repeat=1").unwrap();
        });
        for comment in comments {
            assert!(saved.contains(comment), "{comment} in {saved}");
        }
        assert!(!saved.contains("timeline"), "{saved}");

        // Taking the table away again leaves what the document held.
        let event = parse(&saved);
        let (field, table) = held_table(&event).unwrap();
        assert_eq!(field, "instrument.stingers");
        assert_eq!(
            table.entries,
            [stinger("hit", "one", MusicSync::Immediate, 1.0)]
        );
        let cleared = authored(&saved, |event| apply_rows(event, "").unwrap());
        assert_eq!(parse(&cleared), parse(&document));
        assert!(!cleared.contains("stingers"), "{cleared}");
    }
}

#[test]
fn a_row_the_runtime_would_refuse_changes_nothing() {
    let refused = [
        ("hit", "is not <trigger> -> <event>"),
        (" -> one", "trigger: must not be empty"),
        ("hit -> ", "event: must not be empty"),
        ("hit -> one\nhit -> two", "must be unique in the table"),
        (
            "hit -> one, dont_repeat=-1",
            "must be finite and non-negative",
        ),
        ("hit -> one, dont_repeat=soon", "'soon' is not a number"),
        ("hit -> one, dont_repeat=NaN", "'NaN' is not a number"),
        ("hit -> one, sync=sometime", "'sometime' is not immediate"),
        ("hit -> one, sync=next_cue", "'next_cue' is not immediate"),
        ("hit -> one, volume=1", "'volume=1' is not sync="),
        ("hit -> one, sync=next_bar,", "'' is not sync="),
    ];
    let source = authored(&event_playing("one"), |event| {
        apply_rows(event, "kept -> one").unwrap();
    });
    let before = parse(&source);
    for (row, part) in refused {
        let mut event = before.clone();
        let diagnostic = apply_rows(&mut event, row).unwrap_err();
        assert!(diagnostic.is_error(), "{row}");
        assert!(diagnostic.message.contains(part), "{row}: {diagnostic}");
        let field = diagnostic.field.as_deref().unwrap_or_default();
        assert!(
            field.starts_with("timeline.stingers"),
            "{row}: {diagnostic}"
        );
        assert_eq!(event, before, "{row}");
    }
}

#[test]
fn a_trigger_nobody_declares_and_an_event_that_does_not_resolve_are_reported() {
    let event = parse(&authored(&event_playing("one"), |event| {
        apply_rows(event, "known -> good\nnew -> gone").unwrap();
    }));
    let declared = BTreeSet::from(["known".to_owned(), "other".to_owned()]);
    let resolve = |reference: &str| {
        (reference == "gone").then(|| "names no asset in this project".to_owned())
    };
    assert_eq!(
        stinger_problems(&event, &declared, &resolve),
        [
            Diagnostic::warning(
                Some("timeline.stingers.entries[1].trigger"),
                "No saved event declares trigger 'new'. The project's triggers are known, other.",
            ),
            Diagnostic::error(
                Some("timeline.stingers.entries[1].event"),
                "Stinger 'new' plays 'gone', which names no asset in this project.",
            ),
        ]
    );

    // A project with no triggers at all has no list to offer.
    assert_eq!(
        stinger_problems(&event, &BTreeSet::new(), &|_| None),
        [
            Diagnostic::warning(
                Some("timeline.stingers.entries[0].trigger"),
                "No saved event declares trigger 'known'.",
            ),
            Diagnostic::warning(
                Some("timeline.stingers.entries[1].trigger"),
                "No saved event declares trigger 'new'.",
            ),
        ]
    );

    // A container's report names its own table, and a clean table has nothing to say.
    let score = parse(&authored(&playlist("a"), |event| {
        apply_rows(event, "new -> good").unwrap();
    }));
    let problems = stinger_problems(&score, &declared, &resolve);
    assert_eq!(
        problems[0].field.as_deref(),
        Some("instrument.stingers.entries[0].trigger")
    );
    assert_eq!(problems.len(), 1);
    let clean = BTreeSet::from(["new".to_owned()]);
    assert!(stinger_problems(&score, &clean, &resolve).is_empty());

    // An instrument that holds no table has nothing to report.
    assert!(stinger_problems(&parse(&switch()), &declared, &resolve).is_empty());
}

#[test]
fn every_table_declares_what_it_names() {
    let single = parse(&authored(&event_playing("one"), |event| {
        apply_rows(event, "on-timeline -> a").unwrap();
    }));
    let score = parse(&authored(&playlist("a"), |event| {
        apply_rows(event, "on-playlist -> a").unwrap();
    }));
    let moods = parse(&authored(&music_switch("a"), |event| {
        apply_rows(event, "on-switch -> a\non-timeline -> a").unwrap();
    }));
    let ground = parse(&switch());
    let events = [single, score, moods, ground];
    assert_eq!(
        declared_triggers(events.iter()),
        BTreeSet::from([
            "on-playlist".to_owned(),
            "on-switch".to_owned(),
            "on-timeline".to_owned(),
        ])
    );
}

#[test]
fn a_saved_stinger_lands_on_the_sync_it_was_authored_with() {
    // At this tempo a beat is 6000 samples and a bar 24000.
    let cases = [
        ("immediate", POST),
        ("next_beat", 6_000),
        ("next_bar", 24_000),
        ("next_cue drop", 12_000),
        ("exit_cue", 18_000),
    ];
    for (sync, start) in cases {
        let mut stage = Stage::new();
        stage.set_bpm(BPM);
        let clip = stage.ramp("music", MUSIC_FRAMES);
        let hit = hit_event(&stage);
        let saved = authored(&event_playing(&clip), |event| {
            apply_rows(event, &format!("hit -> {hit}, sync={sync}")).unwrap();
            timeline_text(event, MARKERS, "0.25 drop").unwrap();
            segment_text(event, EXIT, "0.375").unwrap();
        });
        let id = stage.play(&saved);
        stage.render(POST);
        stage.events().post_trigger(id, "hit").unwrap();
        stage.update();
        stage.render(start + HIT_FRAMES + 512 - POST);
        let status = stage.events().trigger_status(id, "hit").unwrap();
        assert_eq!(status.last_start_sample, Some(start as u64), "{sync}");
        assert_eq!(status.error, None, "{sync}");
        assert!(!status.pending, "{sync}");
        assert_heard(&stage, &[start]);
    }
}

/// Post `hit` three times against a table of `next_beat, dont_repeat=0.25`, which is
/// 12000 samples: the first lands on the beat at 6000, the second would land inside
/// the quiet time at 12000, and the third lands exactly where it ends, at 18000.
fn assert_will_not_repeat(stage: &mut Stage, saved: &str) {
    let id = stage.play(saved);
    stage.render(POST);
    for (until, last_start) in [(7_168, 6_000), (13_056, 6_000), (21_504, 18_000)] {
        stage.events().post_trigger(id, "hit").unwrap();
        stage.update();
        stage.render(until - stage.heard.len());
        let status = stage.events().trigger_status(id, "hit").unwrap();
        assert_eq!(status.last_start_sample, Some(last_start), "by {until}");
        assert_eq!(status.error, None, "by {until}");
        assert!(!status.pending, "by {until}");
    }
    assert_heard(stage, &[6_000, 18_000]);
}

#[test]
fn a_saved_stinger_stays_quiet_for_its_authored_time_on_every_table() {
    let row = |hit: &str| format!("hit -> {hit}, sync=next_beat, dont_repeat=0.25");

    let mut stage = Stage::new();
    stage.set_bpm(BPM);
    let clip = stage.ramp("music", MUSIC_FRAMES);
    let hit = hit_event(&stage);
    let saved = authored(&event_playing(&clip), |event| {
        apply_rows(event, &row(&hit)).unwrap();
    });
    assert_will_not_repeat(&mut stage, &saved);

    for container in [playlist, music_switch] {
        let mut stage = Stage::new();
        stage.set_bpm(BPM);
        let clip = stage.ramp("music", MUSIC_FRAMES);
        let hit = hit_event(&stage);
        let segment = bank_event(&stage, "segment", &event_playing(&clip));
        let saved = authored(&container(&segment), |event| {
            apply_rows(event, &row(&hit)).unwrap();
        });
        assert_will_not_repeat(&mut stage, &saved);
    }
}

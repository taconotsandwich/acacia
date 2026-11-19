//! The playlist panel in the real editor: a tree is made, moved and undone by
//! pointer, and each proof reads the file.

use super::stage::Stage;
use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::{managed_session_turn, pointer_frame, run_until_idle};
use acacia_ui::{UiDocumentStore, UiSelectionKey};
use acacia_ui_api::UiScrollAlignment;

const SAVE: &str = "audio-doc-save";
const UNDO: &str = "audio-doc-undo";
const REDO: &str = "audio-doc-redo";
const CLOSE: &str = "audio-doc-close";
const ROWS: &str = "playlist-rows";
const ROW: &str = "playlist-row";
const MAKE: &str = "playlist-make";
const REFERENCE: &str = "playlist-reference";
const ADD_SEGMENT: &str = "playlist-add-segment";
const ADD_GROUP: &str = "playlist-add-group";
const REMOVE: &str = "playlist-remove";
const UP: &str = "playlist-up";
const DOWN: &str = "playlist-down";
const INTO: &str = "playlist-into";
const OUT: &str = "playlist-out";
const WRAP: &str = "playlist-wrap";
const EVENT: &str = "playlist-event";
const LOOPS: &str = "playlist-loops";
const WEIGHT: &str = "playlist-weight";
const SHUFFLE: &str = "playlist-shuffle";
const PARAMETERS: &str = "playlist-parameters";
const INHERIT_PARAMETERS: &str = "playlist-inherit-parameters";
const INHERIT_BUS: &str = "playlist-inherit-bus";
const NOTE: &str = "playlist-note";
const PICKED: &str = "playlist-picked";
const SELECTION: &str = "playlist-selection";
const INHERITS: &str = "playlist-inherits";
const HEADER: &str = "# Footsteps on every surface.\n";
const INTRO: &str = "project://assets/audio/intro.acaciadata";
const VERSE: &str = "project://assets/audio/verse.acaciadata";
const OUTRO: &str = "project://assets/audio/outro.acaciadata";
const OWN: &str = "project://assets/audio/footstep.acaciadata";
const GONE: &str = "project://assets/audio/gone.acaciadata";
const SCORE: &str = "assets/audio/score.acaciadata";
const OUTRO_ASSET: &str = "assets/audio/outro.acaciadata";
const MOVED: &str = "Move Playlist Entry";
/// A parameter every event the playlist starts declares, so the playlist may
/// override it for each segment it starts.
const MOOD: &str = "\n[[parameters]]\nname = \"mood\"\n\n[parameters.kind]\ntype = \"continuous\"\nmin = 0.0\nmax = 1.0\ndefault = 0.0\n";

pub(in crate::audio_authoring) fn event_text(name: &str) -> String {
    format!(
        "type = \"acacia.audio.audioevent\"\nname = \"{name}\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n"
    )
}

/// Put a document in the project the way a person saving one there would.
pub(in crate::audio_authoring) fn add_asset(
    editor: &Documents,
    path: &str,
    contents: impl AsRef<[u8]>,
) {
    std::fs::write(editor.project.path().join(path), contents).unwrap();
    let path = path.to_owned();
    editor
        .thread
        .handle()
        .with_session(move |session| {
            assert!(session.register_asset(&path).is_success());
            assert!(session.refresh_assets().is_success());
            let imported = session.import_asset(&path);
            assert!(imported.is_success(), "{imported:?}");
        })
        .unwrap();
}

/// Whether the project lists the asset at `path` yet: an import lands in its
/// own time, and only a listed asset opens or passes a reference check.
pub(in crate::audio_authoring) fn listed(editor: &Documents, path: &'static str) -> bool {
    editor
        .thread
        .handle()
        .with_services(move |services| {
            services
                .session()
                .borrow()
                .snapshot()
                .assets
                .iter()
                .any(|asset| asset.path == path)
        })
        .unwrap()
}

fn open(path: &str) -> Documents {
    let mut editor = Documents::window_on(AUDIO_WINDOW, |root| {
        for (name, asset) in [
            ("intro", "assets/audio/intro.acaciadata"),
            ("verse", "assets/audio/verse.acaciadata"),
            ("outro", OUTRO_ASSET),
        ] {
            std::fs::write(root.join(asset), format!("{}{MOOD}", event_text(name))).unwrap();
        }
        std::fs::write(root.join(SCORE), score_text()).unwrap();
    });
    editor.open_asset(path);
    editor.open_panel(ROWS);
    editor
}

fn label(editor: &Documents) -> String {
    editor.thread.handle().read().snapshot.undo_label.clone()
}

/// What each row of the list reads, top to bottom.
fn rows(editor: &Documents) -> Vec<String> {
    let Some(canvas) = editor.canvas(ROWS) else {
        return Vec::new();
    };
    let store = editor.app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    let view = document.element_handle(ROWS).unwrap();
    (0..)
        .map_while(|key| document.collection_item_handle(view, &UiSelectionKey::Integer(key), ROW))
        .map(|row| acacia_ui::presentation_text(document, row).unwrap_or_default())
        .collect()
}

fn settle_rows(editor: &mut Documents, expected: &[&str]) {
    let what = format!("the rows read {expected:?}");
    editor.settle(&what, |editor| rows(editor) == expected);
}

/// Press row `key` with the pointer.
fn click_row(editor: &mut Documents, key: i64) {
    let canvas = editor.canvas(ROWS).unwrap();
    let item = UiSelectionKey::Integer(key);
    {
        let store = editor.app.world.resource_mut::<UiDocumentStore>();
        let document = store.get_mut(canvas).unwrap();
        let view = document.element_handle(ROWS).unwrap();
        let row = document.collection_item_handle(view, &item, ROW).unwrap();
        acacia_ui::try_presentation_scroll_into_view(
            document,
            None,
            canvas,
            row,
            UiScrollAlignment::Center,
            UiScrollAlignment::Nearest,
        )
        .unwrap();
    }
    run_until_idle(&mut editor.app);
    let center = {
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let view = document.element_handle(ROWS).unwrap();
        let row = document.collection_item_handle(view, &item, ROW).unwrap();
        let rect = acacia_ui::presentation_element_rect(&editor.app.world, document, row).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    pointer_frame(&mut editor.app, center, true);
    pointer_frame(&mut editor.app, center, false);
    run_until_idle(&mut editor.app);
}

/// Press a row and wait for the panel to say what it picked.
fn pick(editor: &mut Documents, key: i64, what: &str) {
    click_row(editor, key);
    let wanted = format!("Selected: {what}");
    editor.settle(&wanted, |editor| editor.shown(PICKED) == wanted);
}

fn add_segment(editor: &mut Documents, reference: &str) {
    editor.type_into(REFERENCE, reference);
    editor.click(ADD_SEGMENT);
}

/// The place `part` first appears in `text`, which must hold it.
fn place(text: &str, part: &str) -> usize {
    text.find(part)
        .unwrap_or_else(|| panic!("no {part} in {text}"))
}

fn score_text() -> String {
    format!(
        "# The score, by hand.\ntype = \"acacia.audio.audioevent\"\nname = \"score\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\ntype = \"playlist\"\n\n[instrument.root]\ntype = \"group\"\nselection = \"sequential\"\n\n# The tune.\n[[instrument.root.children]]\ntype = \"segment\"\nevent = \"{INTRO}\"\n\n[[instrument.root.children]]\ntype = \"segment\"\nevent = \"{VERSE}\"\n\n[[instrument.root.children]]\ntype = \"segment\"\nevent = \"{OUTRO}\"\n\n[[instrument.stingers.entries]]\ntrigger = \"hit\"\nevent = \"{OUTRO}\"\ndont_repeat_seconds = 2.5\n"
    )
}

#[test]
fn a_playlist_made_in_the_panel_saves_only_a_valid_tree_and_keeps_every_field() {
    let _turn = managed_session_turn();
    let mut editor = open(EVENT_PATH);
    let seed = editor.disk(EVENT_PATH);
    editor.settle("the note says what the event plays", |editor| {
        editor.shown(NOTE).contains("single")
    });

    // A new playlist is a draft until it holds something to play.
    editor.click(MAKE);
    editor.settle_status("Unsaved changes");
    settle_rows(&mut editor, &["sequential group of 0"]);
    editor.settle("the note says why", |editor| {
        editor.shown(NOTE).contains("at least one child")
    });
    editor.click(SAVE);
    editor.settle_diagnostic("at least one child");
    assert_eq!(editor.disk(EVENT_PATH), seed);

    // What the document's checks refuse writes nothing, and the draft stays.
    add_segment(&mut editor, GONE);
    editor.settle_diagnostic("gone.acaciadata");
    assert_eq!(editor.disk(EVENT_PATH), seed);
    settle_rows(&mut editor, &["sequential group of 0"]);
    add_segment(&mut editor, OWN);
    editor.settle_diagnostic("cycle");
    assert_eq!(editor.disk(EVENT_PATH), seed);
    add_segment(&mut editor, "");
    editor.settle_diagnostic("must not be empty");
    assert_eq!(editor.disk(EVENT_PATH), seed);

    // The first real segment writes the playlist with it.
    add_segment(&mut editor, INTRO);
    let intro = format!("|   {INTRO}");
    settle_rows(&mut editor, &["sequential group of 1", &intro]);
    editor.settle_status("Saved");
    let first = editor.disk(EVENT_PATH);
    assert!(first.starts_with(HEADER), "{first}");
    assert!(first.contains("type = \"playlist\""), "{first}");
    assert!(!first.contains("step.wav"), "{first}");

    // Making it and its first segment are one step, back to the file as it was.
    editor.click(UNDO);
    editor.settle("one undo takes both back", |editor| {
        editor.disk(EVENT_PATH) == seed
    });
    editor.settle("the panel offers to make one again", |editor| {
        rows(editor).is_empty()
    });
    editor.click(REDO);
    editor.settle("redo brings both back", |editor| {
        editor.disk(EVENT_PATH) == first
    });
    settle_rows(&mut editor, &["sequential group of 1", &intro]);

    // A group, moved around by its buttons.
    add_segment(&mut editor, VERSE);
    editor.type_into(REFERENCE, OUTRO);
    editor.click(ADD_GROUP);
    let verse = format!("|   {VERSE}");
    let outro = format!("|   |   {OUTRO}");
    settle_rows(
        &mut editor,
        &[
            "sequential group of 3",
            &intro,
            &verse,
            "|   sequential group of 1",
            &outro,
        ],
    );
    editor.click(SHUFFLE);
    editor.settle("the group says how it picks", |editor| {
        editor.shown(SELECTION).starts_with("shuffle")
    });
    editor.type_into(LOOPS, "3");
    editor.type_into(WEIGHT, "0.5");

    // Everything a row holds, typed on a row the pointer picks.
    pick(&mut editor, 1, INTRO);
    editor.type_into(LOOPS, "0");
    editor.type_into(WEIGHT, "2");
    pick(&mut editor, 2, VERSE);
    editor.type_into(EVENT, OUTRO);
    editor.type_into(PARAMETERS, "mood=0.25");
    editor.click(INHERIT_PARAMETERS);
    editor.click(INHERIT_BUS);
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with(HEADER), "{saved}");
    for part in [
        "selection = \"shuffle\"",
        "loop_count = 3",
        "weight = 0.5",
        "loop_count = 0",
        "weight = 2",
        "mood = 0.25",
        "inherit_parameters = true",
        "inherit_bus = true",
    ] {
        assert!(saved.contains(part), "{part} in {saved}");
    }

    // Closing and opening it again shows what was saved.
    let expected = [
        "sequential group of 3".to_owned(),
        format!("|   {INTRO}, until stopped, weight 2"),
        format!("|   {OUTRO}"),
        "|   shuffle group of 1, 3 times, weight 0.5".to_owned(),
        format!("|   |   {OUTRO}"),
    ];
    let expected: Vec<&str> = expected.iter().map(String::as_str).collect();
    editor.click(CLOSE);
    editor.settle("the window goes home", |editor| !editor.has(ROWS));
    editor.open_asset(EVENT_PATH);
    editor.open_panel(ROWS);
    settle_rows(&mut editor, &expected);
    assert_eq!(editor.disk(EVENT_PATH), saved);
    assert_eq!(
        editor.shown(INHERITS),
        "Each segment follows the parent's parameters, on the parent's bus"
    );
    assert_eq!(editor.shown(PARAMETERS), "mood=0.25");
    pick(&mut editor, 3, "shuffle group of 1, 3 times, weight 0.5");
    assert!(editor.shown(SELECTION).starts_with("shuffle"));
    assert_eq!(editor.shown(LOOPS), "3");
    assert_eq!(editor.shown(WEIGHT), "0.5");

    // A tree the runtime would refuse shows why and writes nothing.
    pick(&mut editor, 1, &format!("{INTRO}, until stopped, weight 2"));
    assert_eq!(editor.shown(EVENT), INTRO);
    assert_eq!(editor.shown(LOOPS), "0");
    assert_eq!(editor.shown(WEIGHT), "2");
    editor.type_into(WEIGHT, "0");
    editor.settle("the note says why", |editor| {
        editor.shown(NOTE).contains("finite and positive")
    });
    editor.click(SAVE);
    editor.settle_diagnostic("finite and positive");
    assert_eq!(editor.disk(EVENT_PATH), saved);
    editor.click(UNDO);
    editor.settle_status("Saved");

    click_row(&mut editor, 4);
    editor.click(REMOVE);
    editor.settle_diagnostic("at least one child");
    assert_eq!(editor.disk(EVENT_PATH), saved);
    settle_rows(&mut editor, &expected);
    editor.stop();
}

#[test]
fn one_reorder_is_one_undo_step_and_undo_restores_the_file() {
    let _turn = managed_session_turn();
    let mut editor = open(SCORE);
    let seed = editor.disk(SCORE);
    assert_eq!(seed, score_text());
    let intro = format!("|   {INTRO}");
    let verse = format!("|   {VERSE}");
    let outro = format!("|   {OUTRO}");
    let top = "sequential group of 3";
    settle_rows(&mut editor, &[top, &intro, &verse, &outro]);

    pick(&mut editor, 3, OUTRO);
    editor.click(UP);
    editor.settle("the move is journaled", |editor| label(editor) == MOVED);
    settle_rows(&mut editor, &[top, &intro, &outro, &verse]);
    let moved = editor.disk(SCORE);
    assert!(moved.starts_with("# The score, by hand.\n"), "{moved}");
    assert!(place(&moved, INTRO) < place(&moved, OUTRO));
    assert!(place(&moved, OUTRO) < place(&moved, VERSE));
    for part in ["trigger = \"hit\"", "dont_repeat_seconds = 2.5"] {
        assert!(moved.contains(part), "{part} in {moved}");
    }

    // At the top of the list nothing moves, and nothing is journaled.
    pick(&mut editor, 1, INTRO);
    editor.click(UP);
    pick(&mut editor, 2, OUTRO);
    assert_eq!(editor.disk(SCORE), moved);
    assert_eq!(label(&editor), MOVED);

    editor.click(UNDO);
    editor.settle("one undo takes the move back", |editor| {
        editor.disk(SCORE) == seed
    });
    settle_rows(&mut editor, &[top, &intro, &verse, &outro]);
    assert_ne!(label(&editor), MOVED, "the move was one entry");

    editor.click(REDO);
    editor.settle("redo puts it back", |editor| editor.disk(SCORE) == moved);
    settle_rows(&mut editor, &[top, &intro, &outro, &verse]);

    // Into a group and out of it, each one step that keeps the rest.
    pick(&mut editor, 2, OUTRO);
    editor.click(DOWN);
    settle_rows(&mut editor, &[top, &intro, &verse, &outro]);
    pick(&mut editor, 2, VERSE);
    editor.click(WRAP);
    let nested = format!("|   |   {VERSE}");
    settle_rows(
        &mut editor,
        &[top, &intro, "|   sequential group of 1", &nested, &outro],
    );
    click_row(&mut editor, 4);
    editor.click(INTO);
    let last = format!("|   |   {OUTRO}");
    settle_rows(
        &mut editor,
        &[
            "sequential group of 2",
            &intro,
            "|   sequential group of 2",
            &nested,
            &last,
        ],
    );
    let inside = editor.disk(SCORE);
    editor.click(OUT);
    settle_rows(
        &mut editor,
        &[top, &intro, "|   sequential group of 1", &nested, &outro],
    );
    editor.click(UNDO);
    editor.settle("undo puts it back in", |editor| {
        editor.disk(SCORE) == inside
    });
    assert!(inside.contains("trigger = \"hit\""), "{inside}");
    editor.stop();
}

/// An override the started segments cannot take is refused with its reason,
/// as the runtime would refuse each start, and the file keeps what it held.
/// The parameter every segment declares saves.
#[test]
fn an_override_the_segments_cannot_take_is_refused_and_writes_nothing() {
    let _turn = managed_session_turn();
    let mut editor = open(SCORE);
    let seed = editor.disk(SCORE);
    let intro = format!("|   {INTRO}");
    let verse = format!("|   {VERSE}");
    let outro = format!("|   {OUTRO}");
    settle_rows(
        &mut editor,
        &["sequential group of 3", &intro, &verse, &outro],
    );

    pick(&mut editor, 1, INTRO);
    editor.type_into(PARAMETERS, "tempo=0.5");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_diagnostic("cannot take the override 'tempo', so it would start nothing");
    editor.settle_diagnostic("unknown event parameter override");
    assert_eq!(editor.disk(SCORE), seed);

    editor.type_into(PARAMETERS, "mood=0.25");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(SCORE);
    assert!(saved.contains("mood = 0.25"), "{saved}");
    assert!(!saved.contains("tempo"), "{saved}");
    editor.stop();
}

#[test]
fn the_tree_made_by_pointer_here_plays_in_the_order_and_passes_it_shows() {
    const A: u32 = 4_800;
    const B: u32 = 6_000;
    const C: u32 = 7_200;
    let _turn = managed_session_turn();
    let mut editor = open(EVENT_PATH);
    editor.settle("the note says what the event plays", |editor| {
        editor.shown(NOTE).contains("single")
    });
    editor.click(MAKE);
    editor.settle_status("Unsaved changes");
    for segment in [INTRO, VERSE, OUTRO] {
        add_segment(&mut editor, segment);
    }
    let intro = format!("|   {INTRO}");
    let verse = format!("|   {VERSE}");
    let outro = format!("|   {OUTRO}");
    settle_rows(
        &mut editor,
        &["sequential group of 3", &intro, &verse, &outro],
    );

    // Outro before verse, then both in a group that plays twice.
    pick(&mut editor, 3, OUTRO);
    editor.click(UP);
    settle_rows(
        &mut editor,
        &["sequential group of 3", &intro, &outro, &verse],
    );
    pick(&mut editor, 2, OUTRO);
    editor.click(WRAP);
    pick(&mut editor, 4, VERSE);
    editor.click(INTO);
    let (wrapped_outro, wrapped_verse) = (format!("|   |   {OUTRO}"), format!("|   |   {VERSE}"));
    settle_rows(
        &mut editor,
        &[
            "sequential group of 2",
            &intro,
            "|   sequential group of 2",
            &wrapped_outro,
            &wrapped_verse,
        ],
    );
    pick(&mut editor, 2, "sequential group of 2");
    editor.type_into(LOOPS, "2");
    editor.click(SAVE);
    editor.settle("the file holds the passes", |editor| {
        editor.disk(EVENT_PATH).contains("loop_count = 2")
    });
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with(HEADER), "{saved}");

    // Each segment a ramp of its own length, so each run names what played.
    let mut stage = Stage::new();
    let mut playable = saved;
    for (name, reference, frames) in [("a", INTRO, A), ("b", VERSE, B), ("c", OUTRO, C)] {
        let clip = stage.clip(&format!("{name}-clip"), frames);
        let event = stage.event(
            name,
            &event_text(name).replace("project://assets/step.wav", &clip),
        );
        playable = playable.replace(reference, &event);
    }
    stage.play(&playable);
    stage.render((A + 2 * (B + C) + A) as usize);
    let runs: Vec<(u32, usize)> = stage
        .heard
        .chunk_by(|before, after| *after == *before + 1)
        .filter(|run| run.len() > 1)
        .map(|run| (run[0], run.len()))
        .collect();
    assert_eq!(
        runs,
        [
            (0, A as usize),
            (0, C as usize),
            (0, B as usize),
            (0, C as usize),
            (0, B as usize),
        ]
    );
    editor.stop();
}

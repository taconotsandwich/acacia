//! Timeline and transition rows in the real panels: pointer frames drive the
//! marker strip, typing drives the rows, and each proof reads the file.

use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::{managed_session_turn, pointer_frame, run_until_idle};
use acacia_ui_api::UiBindingId;
use acacia_ui_mount::{UiBindingValue, UiDocumentStore, presentation_binding};

const SAVE: &str = "audio-doc-save";
const UNDO: &str = "audio-doc-undo";
const MARKERS: &str = "timeline-markers";
const LOOP: &str = "timeline-loop";
const ACTIONS: &str = "timeline-actions";
const TEMPO: &str = "stretch-tempo";
const POINT: &str = "markers-point-0";
const ROWS: &str = "transition-rows";
const HEADER: &str = "# Footsteps on every surface.\n";
const MOVED: &str = "Move Curve Point";

fn open(landmark: &str) -> Documents {
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.open_asset(EVENT_PATH);
    editor.open_panel(landmark);
    editor
}

fn label(editor: &Documents) -> String {
    editor.thread.handle().read().snapshot.undo_label.clone()
}

fn line(editor: &Documents) -> String {
    let Some(canvas) = editor.canvas(POINT) else {
        return String::new();
    };
    let store = editor.app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    match presentation_binding(document, UiBindingId::from_name("markers-line")) {
        Ok(Some(UiBindingValue::Text(path))) => path.to_string(),
        _ => String::new(),
    }
}

/// Where the first marker's handle sits across the window.
fn handle(editor: &Documents) -> f32 {
    editor.center(POINT)[0]
}

/// Whether the handle sits at `x`: layout rounds, and the seconds were floats.
fn sits_at(editor: &Documents, x: f32) -> bool {
    (handle(editor) - x).abs() < 0.5
}

/// The number the saved document holds under `key`, as the runtime's type. A
/// staged array comes back as inline tables, so a key need not start its line.
fn saved_number(text: &str, key: &str) -> f32 {
    let prefix = format!("{key} = ");
    let (_, rest) = text
        .split_once(prefix.as_str())
        .unwrap_or_else(|| panic!("no {key} in {text}"));
    let end = rest.find([',', ' ', '}', '\n']).unwrap_or(rest.len());
    rest[..end].parse().unwrap()
}

fn pointer(editor: &mut Documents, at: [f32; 2], pressed: bool) {
    pointer_frame(&mut editor.app, at, pressed);
    run_until_idle(&mut editor.app);
}

/// Press on `id`, travel `by` in five moves, and stay pressed.
fn drag(editor: &mut Documents, id: &str, by: f32) -> [f32; 2] {
    let from = editor.center(id);
    pointer(editor, from, true);
    for step in 1..=5 {
        let part = step as f32 / 5.0;
        pointer(editor, [from[0] + by * part, from[1]], true);
    }
    [from[0] + by, from[1]]
}

#[test]
fn rows_typed_in_the_panels_reach_the_file_and_leave_the_rest_alone() {
    let _turn = managed_session_turn();
    let mut editor = open(MARKERS);
    editor.type_into(MARKERS, "0.1 intro");
    editor.settle_status("Unsaved changes");
    editor.type_into(LOOP, "0.1..0.2 groove");
    editor.type_into(ACTIONS, "0.1 global cue=1");
    editor.type_into(TEMPO, "0.5");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with(HEADER), "{saved}");
    for part in [
        "intro",
        "groove",
        "set_global_parameter",
        "clip = \"project://assets/step.wav\"",
    ] {
        assert!(saved.contains(part), "{part} in {saved}");
    }
    assert_eq!(saved_number(&saved, "tempo"), 0.5);

    editor.open_panel(ROWS);
    editor.type_into(ROWS, "to-intro -> marker intro, at=next_bar");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with(HEADER), "{saved}");
    for part in ["to-intro", "next_bar", "groove"] {
        assert!(saved.contains(part), "{part} in {saved}");
    }

    // A row the runtime cannot read is refused where it was typed.
    editor.type_into(ROWS, "to-intro goes somewhere");
    editor.settle_diagnostic("<destination>");
    assert!(editor.disk(EVENT_PATH).contains("to-intro"));
    editor.stop();
}

#[test]
fn one_drag_on_the_strip_is_one_undo_entry_and_escape_takes_it_back() {
    let _turn = managed_session_turn();
    let mut editor = open(MARKERS);
    editor.type_into(MARKERS, "0.1 intro");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    editor.settle("the strip shows the marker", |editor| {
        !line(editor).is_empty()
    });
    let seed = editor.disk(EVENT_PATH);
    let home = handle(&editor);

    // The lane runs one second across 400 pixels, so 40 is a tenth.
    let to = drag(&mut editor, POINT, 40.0);
    assert!(
        sits_at(&editor, home + 40.0),
        "the handle previews the gesture"
    );
    assert_eq!(editor.disk(EVENT_PATH), seed, "a preview writes nothing");
    assert_ne!(label(&editor), MOVED, "a preview adds no entry");

    pointer(&mut editor, to, false);
    editor.settle("the release commits", |editor| label(editor) == MOVED);
    let moved = editor.disk(EVENT_PATH);
    assert!(moved.starts_with(HEADER), "{moved}");
    assert!(moved.contains("name = \"intro\""), "{moved}");
    assert_eq!(saved_number(&moved, "position_seconds"), 0.2);

    editor.click(UNDO);
    editor.settle("one undo takes the whole drag back", |editor| {
        editor.disk(EVENT_PATH) == seed
    });
    editor.settle("the strip follows the undo", |editor| sits_at(editor, home));
    assert_ne!(label(&editor), MOVED, "the drag was one entry");

    let to = drag(&mut editor, POINT, 40.0);
    assert!(sits_at(&editor, home + 40.0));
    crate::viewport::keys(&mut editor.app, &[("Escape", true), ("Escape", false)]);
    editor.settle("Escape puts the handle back", |editor| {
        sits_at(editor, home)
    });
    pointer(&mut editor, to, false);
    assert!(
        sits_at(&editor, home),
        "what is left of the gesture does nothing"
    );
    assert_eq!(editor.disk(EVENT_PATH), seed, "Escape writes nothing");
    assert_ne!(label(&editor), MOVED, "Escape adds no entry");
    editor.stop();
}

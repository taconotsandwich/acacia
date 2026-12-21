//! A crossfade's curve in the real panel: pointer frames drive the handles the
//! document lays out, and each proof reads the file, the undo label and the
//! line the panel draws.

use super::*;
use acacia_ui_api::UIBindingId;
use acacia_ui_mount::presentation_binding;

const NAME: &str = "blend-layer-name";
const POINT: &str = "blend-point-1";
pub(super) const LAYERED: &str = r#"# Two layers over the mix.
type = "acacia.audio.audioevent"
name = "blend"
bus = "Master"
priority = 128
max_instances = 32
stealing = "oldest"

[[parameters]]
name = "mix"

[parameters.kind]
type = "continuous"
min = 0.0
max = 1.0
default = 0.0

[instrument]
type = "layered"

[[instrument.layers]]
clip = "project://assets/step.wav"

[instrument.layers.crossfade]
parameter = "mix"
start = 0.0
end = 1.0
fade_in = 0.25
fade_out = 0.25

[[instrument.layers]]
clip = "project://assets/step.wav"
"#;

pub(super) fn label(editor: &Documents) -> String {
    editor.thread.handle().read().snapshot.undo_label.clone()
}

pub(super) fn line(editor: &Documents) -> String {
    let Some(canvas) = editor.canvas(POINT) else {
        return String::new();
    };
    let store = editor.app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    match presentation_binding(document, UIBindingId::from_name("blend-line")) {
        Ok(Some(value)) => value.as_text().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

pub(super) fn pointer(editor: &mut Documents, at: [f32; 2], pressed: bool) {
    pointer_frame(&mut editor.app, at, pressed);
    run_until_idle(&mut editor.app);
}

/// Press on `id`, travel `by` in five moves, and stay pressed.
pub(super) fn drag(editor: &mut Documents, id: &str, by: [f32; 2]) -> [f32; 2] {
    let from = editor.revealed_center(id);
    pointer(editor, from, true);
    for step in 1..=5 {
        let part = step as f32 / 5.0;
        pointer(editor, [from[0] + by[0] * part, from[1] + by[1] * part], true);
    }
    [from[0] + by[0], from[1] + by[1]]
}

/// The number the saved document holds under `key`, as the runtime's type. A
/// staged array comes back as inline tables, so a key need not start its line.
fn saved(text: &str, key: &str) -> f32 {
    let prefix = format!("{key} = ");
    let (_, rest) = text
        .split_once(prefix.as_str())
        .unwrap_or_else(|| panic!("no {key} in {text}"));
    let end = rest.find([',', ' ', '}', '\n']).unwrap_or(rest.len());
    rest[..end].parse().unwrap()
}

#[test]
fn handles_on_the_edges_of_the_range_show_whole_and_press_at_their_centre() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.write_outside(EVENT_PATH, LAYERED);
    editor.open_asset(EVENT_PATH);
    editor.open_panel(NAME);
    editor.settle("the curve shows the crossfade", |editor| !line(editor).is_empty());
    let canvas = editor.canvas(POINT).unwrap();
    let mut rows = std::collections::BTreeSet::new();
    for id in ["blend-point-0", "blend-point-1", "blend-point-2", "blend-point-3"] {
        if !editor.has(id) {
            continue;
        }
        let center = editor.revealed_center(id);
        let store = editor.app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(&editor.app.world, id).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&editor.app.world, document, element).unwrap();
        let surface = {
            let surface = document.element_handle(&editor.app.world, "blend-surface").unwrap();
            acacia_ui_mount::presentation_element_rect(&editor.app.world, document, surface).unwrap()
        };
        if rect.width.get() <= 0.0 {
            continue;
        }
        let eps = 0.01;
        assert!(
            rect.x >= surface.x - eps && rect.y >= surface.y - eps,
            "{id} starts inside the clip: {rect:?} in {surface:?}"
        );
        assert!(
            rect.x + rect.width.get() <= surface.x + surface.width.get() + eps
                && rect.y + rect.height.get() <= surface.y + surface.height.get() + eps,
            "{id} ends inside the clip"
        );
        let hit = acacia_ui_mount::presentation_hit_test_window(
            &editor.app.world,
            &store,
            crate::support::PRIMARY_WINDOW_ID,
            center,
        )
        .unwrap();
        assert_eq!(
            hit.element,
            acacia_events::entity_to_u64(element),
            "{id} takes a press at its centre"
        );
        rows.insert(((rect.y - surface.y) as i32, id));
    }
    let tops: Vec<i32> = rows.iter().map(|(top, _)| *top).collect();
    assert!(
        tops.contains(&0),
        "a handle at the top of the range sits on the clip's inner edge: {tops:?}"
    );
    assert!(
        tops.contains(&160),
        "a handle at the bottom of the range sits on the clip's inner edge: {tops:?}"
    );
    editor.stop();
}

#[test]
fn one_drag_on_the_curve_is_one_undo_entry_and_escape_takes_it_back() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.write_outside(EVENT_PATH, LAYERED);
    editor.open_asset(EVENT_PATH);
    editor.open_panel(NAME);
    editor.settle("the curve shows the crossfade", |editor| !line(editor).is_empty());
    let seed = editor.disk(EVENT_PATH);
    let before = label(&editor);
    let home = line(&editor);

    // The surface is 400 pixels across the parameter's one unit.
    let to = drag(&mut editor, POINT, [40.0, 0.0]);
    assert_ne!(line(&editor), home, "the line previews the gesture");
    assert_eq!(editor.disk(EVENT_PATH), seed, "a preview writes nothing");
    assert_eq!(label(&editor), before, "a preview adds no entry");

    pointer(&mut editor, to, false);
    editor.settle("the release commits", |editor| label(editor) == "Move Curve Point");
    let moved = editor.disk(EVENT_PATH);
    assert!(moved.starts_with("# Two layers over the mix.\n"), "{moved}");
    assert_eq!(saved(&moved, "fade_in"), 0.35);
    assert_eq!(saved(&moved, "fade_out"), 0.25);
    assert_eq!(saved(&moved, "start"), 0.0);
    assert_eq!(saved(&moved, "end"), 1.0);

    editor.click(UNDO);
    editor.settle("one undo takes the whole drag back", |editor| {
        editor.disk(EVENT_PATH) == seed
    });
    editor.settle("the curve follows the undo", |editor| line(editor) == home);
    assert_eq!(label(&editor), before, "the drag was one entry");

    let to = drag(&mut editor, POINT, [40.0, 0.0]);
    assert_ne!(line(&editor), home);
    crate::viewport::keys(&mut editor.app, &[("Escape", true), ("Escape", false)]);
    editor.settle("Escape restores the line", |editor| line(editor) == home);
    pointer(&mut editor, to, false);
    assert_eq!(line(&editor), home, "what is left of the gesture does nothing");
    assert_eq!(editor.disk(EVENT_PATH), seed, "Escape writes nothing");
    assert_eq!(label(&editor), before, "Escape adds no entry");
    editor.stop();
}

//! Output rows in the running editor: they go through the mixer's settings
//! route on the schema `AudioConfig` declares, one undo step for each command.

use super::*;

const MIXER_WINDOW: &str = "acacia-audio.mixer";
const MIXER_PATH: &str = "settings/project/audio_mixer.acaciadata";
const RELOAD: &str = "audio-doc-reload";
const UNDO: &str = "audio-doc-undo";
const REDO: &str = "audio-doc-redo";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const NEXT_PANEL: &str = "audio-doc-next-panel";
const ROWS: &str = "output-rows";
const CHECK: &str = "output-check";
const SECONDARY_NAME: &str = "output-secondary-name";
const SECONDARY_BUS: &str = "output-secondary-bus";
const SECONDARY_VOLUME: &str = "output-secondary-volume";
const SECONDARY_SET: &str = "output-secondary-set";
const SECONDARY_REMOVE: &str = "output-secondary-remove";
const ORDER: &str = "output-ambisonic-order";
const ORDER_SET: &str = "output-ambisonic-set";
const OBJECTS_BUS: &str = "output-objects-bus";
const OBJECTS_MAX: &str = "output-objects-max";
const OBJECTS_FALLBACK: &str = "output-objects-fallback";
const OBJECTS_SET: &str = "output-objects-set";
const OBJECTS_CLEAR: &str = "output-objects-clear";
const HAPTIC_BUS: &str = "output-haptic-bus";
const HAPTIC_DEVICE: &str = "output-haptic-device";
const HAPTIC_LOW: &str = "output-haptic-low";
const HAPTIC_HIGH: &str = "output-haptic-high";
const HAPTIC_ATTACK: &str = "output-haptic-attack";
const HAPTIC_RELEASE: &str = "output-haptic-release";
const HAPTIC_HOP: &str = "output-haptic-hop";
const HAPTIC_MODE: &str = "output-haptic-mode";
const HAPTIC_SET: &str = "output-haptic-set";
const HAPTIC_REMOVE: &str = "output-haptic-remove";
const TAKEN: &str = "The engine takes these rows.";
const SECONDARY_LINE: &str =
    "Secondary output Monitor on Music: device default, backend default, -3 dB";
const OBJECTS_LINE: &str = "Audio objects on Stems: up to 8, then Panning";
const HAPTIC_LINE: &str =
    "Haptic bus Music: device 1, low 0.5, high 1.5, attack 5 ms, release 50 ms, hop 128, Rms";

fn set_inputs(editor: &mut Documents, inputs: &[(&str, &str)]) {
    for (id, value) in inputs {
        editor.type_into(id, value);
    }
}

fn settle_without(editor: &mut Documents, part: &'static str) {
    editor.settle(&format!("{ROWS} no longer names {part:?}"), |editor| {
        let rows = editor.shown(ROWS);
        !rows.is_empty() && !rows.contains(part)
    });
}

fn set_secondary(editor: &mut Documents) {
    set_inputs(
        editor,
        &[
            (SECONDARY_NAME, "Monitor"),
            (SECONDARY_BUS, "Music"),
            (SECONDARY_VOLUME, "-3"),
        ],
    );
    editor.click(SECONDARY_SET);
    settle_in(editor, ROWS, SECONDARY_LINE);
}

fn set_objects(editor: &mut Documents) {
    set_inputs(
        editor,
        &[
            (OBJECTS_BUS, "Stems"),
            (OBJECTS_MAX, "8"),
            (OBJECTS_FALLBACK, "Panning"),
        ],
    );
    editor.click(OBJECTS_SET);
    settle_in(editor, ROWS, OBJECTS_LINE);
}

fn set_haptic(editor: &mut Documents) {
    set_inputs(
        editor,
        &[
            (HAPTIC_BUS, "Music"),
            (HAPTIC_DEVICE, "1"),
            (HAPTIC_LOW, "0.5"),
            (HAPTIC_HIGH, "1.5"),
            (HAPTIC_ATTACK, "5"),
            (HAPTIC_RELEASE, "50"),
            (HAPTIC_HOP, "128"),
            (HAPTIC_MODE, "Rms"),
        ],
    );
    editor.click(HAPTIC_SET);
    settle_in(editor, ROWS, HAPTIC_LINE);
}

#[test]
fn output_rows_are_written_undone_and_read_back_from_the_mixer_settings() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(MIXER_WINDOW, |_| {});
    editor.open_panel(ROWS);
    settle_on(&mut editor, ROWS, "Ambisonic order 1");
    settle_on(&mut editor, CHECK, TAKEN);
    let bare = editor.disk(MIXER_PATH);
    assert!(bare.contains("[[buses]]"), "{bare}");

    // Each command writes its rows, and each step can be walked back to.
    set_secondary(&mut editor);
    let with_output = editor.disk(MIXER_PATH);
    assert!(with_output.contains("secondary_outputs"), "{with_output}");
    assert!(with_output.contains("\"Monitor\""), "{with_output}");

    editor.type_into(ORDER, "3");
    editor.click(ORDER_SET);
    settle_in(&mut editor, ROWS, "Ambisonic order 3");
    let with_order = editor.disk(MIXER_PATH);
    assert!(with_order.contains("ambisonic_order = 3"), "{with_order}");

    set_objects(&mut editor);
    let with_objects = editor.disk(MIXER_PATH);
    assert!(with_objects.contains("audio_objects"), "{with_objects}");

    set_haptic(&mut editor);
    let full = editor.disk(MIXER_PATH);
    assert!(full.contains("haptic_buses"), "{full}");
    assert!(full.contains("\"Rms\""), "{full}");
    for line in bare.lines() {
        assert!(full.contains(line), "{line} left the file: {full}");
    }
    settle_on(&mut editor, CHECK, TAKEN);

    // The undo steps are the commands, back to the bytes before each.
    editor.click(UNDO);
    settle_without(&mut editor, "Haptic bus");
    assert_eq!(editor.disk(MIXER_PATH), with_objects);
    editor.click(UNDO);
    settle_without(&mut editor, "Audio objects");
    assert_eq!(editor.disk(MIXER_PATH), with_order);
    editor.click(UNDO);
    settle_in(&mut editor, ROWS, "Ambisonic order 1");
    assert_eq!(editor.disk(MIXER_PATH), with_output);
    editor.click(UNDO);
    settle_on(&mut editor, ROWS, "Ambisonic order 1");
    assert_eq!(editor.disk(MIXER_PATH), bare);

    editor.click(REDO);
    settle_in(&mut editor, ROWS, SECONDARY_LINE);
    assert_eq!(editor.disk(MIXER_PATH), with_output);
    editor.click(REDO);
    settle_in(&mut editor, ROWS, "Ambisonic order 3");
    assert_eq!(editor.disk(MIXER_PATH), with_order);
    editor.click(REDO);
    settle_in(&mut editor, ROWS, OBJECTS_LINE);
    assert_eq!(editor.disk(MIXER_PATH), with_objects);
    editor.click(REDO);
    settle_in(&mut editor, ROWS, HAPTIC_LINE);
    assert_eq!(editor.disk(MIXER_PATH), full);

    // What the panel shows comes from the file, read again.
    editor.click(RELOAD);
    settle_in(&mut editor, ROWS, HAPTIC_LINE);
    editor.click(NEXT_PANEL);
    editor.settle("the panel is left", |editor| editor.canvas(ROWS).is_none());
    editor.open_panel(ROWS);
    for line in [
        "Ambisonic order 3",
        SECONDARY_LINE,
        OBJECTS_LINE,
        HAPTIC_LINE,
    ] {
        settle_in(&mut editor, ROWS, line);
    }
    settle_on(&mut editor, CHECK, TAKEN);
    editor.stop();
}

#[test]
fn a_row_the_engine_refuses_leaves_the_file_and_a_row_can_be_replaced_or_removed() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(MIXER_WINDOW, |_| {});
    editor.open_panel(ROWS);
    settle_on(&mut editor, ROWS, "Ambisonic order 1");
    set_secondary(&mut editor);
    set_haptic(&mut editor);
    let before = editor.disk(MIXER_PATH);

    for (inputs, set, why) in [
        (
            &[(SECONDARY_NAME, "Bad"), (SECONDARY_BUS, "Nowhere")][..],
            SECONDARY_SET,
            "Secondary output 'Bad'",
        ),
        (
            &[(SECONDARY_NAME, "Monitor"), (SECONDARY_VOLUME, "loud")][..],
            SECONDARY_SET,
            "'loud' is not a volume",
        ),
        (&[(ORDER, "6")][..], ORDER_SET, "must be between 1 and 5"),
        (
            &[(OBJECTS_BUS, "Stems"), (OBJECTS_MAX, "0")][..],
            OBJECTS_SET,
            "max_objects",
        ),
        (
            &[(HAPTIC_BUS, "Stems"), (HAPTIC_DEVICE, "1")][..],
            HAPTIC_SET,
            "Haptic bus 'Stems'",
        ),
        (
            &[(HAPTIC_BUS, "Music"), (HAPTIC_MODE, "Loud")][..],
            HAPTIC_SET,
            "'Loud' is not Peak or Rms",
        ),
    ] {
        set_inputs(&mut editor, inputs);
        editor.click(set);
        settle_in(&mut editor, DIAGNOSTICS, why);
        assert_eq!(editor.disk(MIXER_PATH), before);
    }

    // A second row takes the next place; the same name takes the same one.
    set_inputs(
        &mut editor,
        &[
            (SECONDARY_NAME, "Stream"),
            (SECONDARY_BUS, "Stems"),
            (SECONDARY_VOLUME, ""),
        ],
    );
    editor.click(SECONDARY_SET);
    settle_in(&mut editor, ROWS, "Secondary output Stream on Stems");
    settle_in(&mut editor, ROWS, SECONDARY_LINE);
    set_inputs(
        &mut editor,
        &[(SECONDARY_NAME, "Monitor"), (SECONDARY_VOLUME, "-9")],
    );
    editor.click(SECONDARY_SET);
    settle_in(&mut editor, ROWS, "Secondary output Monitor on Stems");
    settle_without(&mut editor, SECONDARY_LINE);
    assert_eq!(
        editor.shown(ROWS).matches("Secondary output").count(),
        2,
        "{}",
        editor.shown(ROWS)
    );

    editor.click(SECONDARY_REMOVE);
    settle_without(&mut editor, "Secondary output Monitor");
    settle_in(&mut editor, ROWS, "Secondary output Stream");
    set_inputs(&mut editor, &[(HAPTIC_BUS, "Music"), (HAPTIC_MODE, "")]);
    editor.click(HAPTIC_REMOVE);
    settle_without(&mut editor, "Haptic bus");

    editor.click(OBJECTS_CLEAR);
    settle_in(&mut editor, DIAGNOSTICS, "no audio objects row");
    set_objects(&mut editor);
    editor.click(OBJECTS_CLEAR);
    settle_without(&mut editor, "Audio objects");
    settle_on(&mut editor, CHECK, TAKEN);
    editor.stop();
}

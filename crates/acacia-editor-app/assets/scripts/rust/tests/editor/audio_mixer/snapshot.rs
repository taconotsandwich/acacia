//! The snapshot mix page: entries reach the file and come back from it, one
//! edit is one undo step, and an audition reads what the runtime renders.

use super::{DIAGNOSTICS, MIXER_PATH, REDO, UNDO, click, disk, show_panel, type_into};
use crate::audio_documents::{AUDIO_WINDOW, Documents, MATERIAL_PATH};
use crate::{managed_session_turn, run_until_idle};

const ENTRIES: &str = "mixer-snapshot-entries";
const RESULT: &str = "mixer-snapshot-result";
const BUS: &str = "mixer-snapshot-bus";
const VOLUME: &str = "mixer-snapshot-volume";
const SLOT: &str = "mixer-snapshot-slot";
const PARAMETER: &str = "mixer-snapshot-parameter";
const VALUE: &str = "mixer-snapshot-value";
const ENTRY: &str = "mixer-snapshot-entry";
const WEIGHT: &str = "mixer-snapshot-weight";
const LAYERS: &str = "mixer-snapshot-layers";
const SET_VOLUME: &str = "mixer-snapshot-set-volume";
const SET_EFFECT: &str = "mixer-snapshot-set-effect";
const REMOVE_VOLUME: &str = "mixer-snapshot-remove-volume";
const AUDITION: &str = "mixer-snapshot-audition";

const SNAPSHOT_PATH: &str = "assets/audio/underwater.acaciadata";
const MIXER: &str = "type = \"AudioMixerSettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses.effects]]\ntype = \"Gain\"\n\n[[buses]]\nname = \"Voice\"\nid = 2\n";
const SNAPSHOT: &str = "type = \"acacia.audio.audiosnapshot\"\nname = \"top\"\npriority = 2\nfuture_key = \"kept\"\nfade_in_seconds = 0.25\nfade_out_seconds = 0.5\n";
// The project's fixture has one snapshot, and this page blends two: an imported
// document it does not use otherwise becomes the other, before anything reads it.
const OTHER: &str = "type = \"acacia.audio.audiosnapshot\"\nname = \"low\"\npriority = 1\nbus_volumes = [[\"Music\", -12.0]]\n";

fn snapshot_page(text: &'static str) -> Documents {
    let write = move |session: &mut acacia_editor::session::EditorSession| {
        let root = std::path::Path::new(session.project_path());
        std::fs::write(root.join(MIXER_PATH), MIXER).unwrap();
        std::fs::write(root.join(SNAPSHOT_PATH), text).unwrap();
        std::fs::write(root.join(MATERIAL_PATH), OTHER).unwrap();
    };
    let mut editor = Documents::package_window(AUDIO_WINDOW, write);
    let opened = editor
        .thread
        .handle()
        .with_services(|services| {
            let asset = services
                .session()
                .borrow()
                .snapshot()
                .assets
                .iter()
                .find(|asset| asset.path == SNAPSHOT_PATH)
                .cloned()
                .ok_or_else(|| format!("no asset at {SNAPSHOT_PATH}"))?;
            services.open_asset_in_extension_window(&asset)
        })
        .unwrap();
    assert_eq!(opened, Ok(true));
    run_until_idle(&mut editor.app);
    show_panel(&mut editor, ENTRIES);
    editor
}

fn add_entries(editor: &mut Documents) {
    type_into(editor, BUS, "Music");
    type_into(editor, VOLUME, "-3");
    click(editor, SET_VOLUME);
    editor.settle("the volume shows", |editor| {
        editor.shown(ENTRIES).contains("Volume 0: Music -3 dB")
    });
    type_into(editor, SLOT, "0");
    type_into(editor, PARAMETER, "gain_db");
    type_into(editor, VALUE, "-6");
    click(editor, SET_EFFECT);
    editor.settle("the effect value shows", |editor| {
        editor
            .shown(ENTRIES)
            .contains("Effect 0: Music effect 0, Gain gain_db = -6")
    });
}

#[test]
fn entries_write_undo_and_read_back_from_the_file() {
    let _turn = managed_session_turn();
    let mut editor = snapshot_page(SNAPSHOT);
    add_entries(&mut editor);
    let both = disk(&editor, SNAPSHOT_PATH);
    assert!(both.contains("bus_volumes"), "{both}");
    assert!(both.contains("effect_params"), "{both}");
    assert!(both.contains("future_key = \"kept\""), "{both}");

    // One edit, one step: undo takes the effect value and leaves the volume.
    click(&mut editor, UNDO);
    editor.settle("the effect value is undone", |editor| {
        editor.shown(ENTRIES).contains("No effect values.")
    });
    let volume_only = disk(&editor, SNAPSHOT_PATH);
    assert!(!volume_only.contains("effect_params"), "{volume_only}");
    assert!(volume_only.contains("bus_volumes"), "{volume_only}");
    assert!(editor.shown(ENTRIES).contains("Volume 0: Music -3 dB"));

    click(&mut editor, REDO);
    editor.settle("the effect value is back", |editor| {
        editor.shown(ENTRIES).contains("Gain gain_db = -6")
    });
    assert_eq!(disk(&editor, SNAPSHOT_PATH), both);

    // Removing one entry leaves the other.
    type_into(&mut editor, ENTRY, "0");
    click(&mut editor, REMOVE_VOLUME);
    editor.settle("the volume is gone", |editor| {
        editor.shown(ENTRIES).contains("No bus volumes.")
    });
    click(&mut editor, UNDO);
    editor.settle("the volume is back", |editor| {
        editor.shown(ENTRIES).contains("Volume 0: Music -3 dB")
    });
    assert_eq!(disk(&editor, SNAPSHOT_PATH), both);
    editor.stop();

    let saved: &'static str = Box::leak(both.into_boxed_str());
    let mut reopened = snapshot_page(saved);
    reopened.settle("the entries read back", |editor| {
        let shown = editor.shown(ENTRIES);
        shown.contains("Volume 0: Music -3 dB")
            && shown.contains("Gain gain_db = -6")
            && shown.contains("Fades in over 0.25 s, out over 0.5 s.")
    });
    reopened.stop();
}

#[test]
fn an_entry_the_mixer_cannot_hold_is_refused_and_writes_nothing() {
    let _turn = managed_session_turn();
    let mut editor = snapshot_page(SNAPSHOT);
    type_into(&mut editor, BUS, "Band");
    type_into(&mut editor, VOLUME, "-3");
    click(&mut editor, SET_VOLUME);
    editor.settle("an unknown bus is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("no bus 'Band'")
    });
    type_into(&mut editor, BUS, "Music");
    type_into(&mut editor, SLOT, "4");
    type_into(&mut editor, PARAMETER, "gain_db");
    type_into(&mut editor, VALUE, "-6");
    click(&mut editor, SET_EFFECT);
    editor.settle("an empty slot is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("Music has no effect 4")
    });
    type_into(&mut editor, SLOT, "0");
    type_into(&mut editor, VALUE, "90");
    click(&mut editor, SET_EFFECT);
    editor.settle("a value out of range is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("outside")
    });
    assert_eq!(disk(&editor, SNAPSHOT_PATH), SNAPSHOT);
    editor.stop();
}

#[test]
fn an_audition_shows_what_the_runtime_makes_of_the_blend() {
    let _turn = managed_session_turn();
    let mut editor = snapshot_page(SNAPSHOT);
    type_into(&mut editor, BUS, "Music");
    type_into(&mut editor, VOLUME, "-3");
    click(&mut editor, SET_VOLUME);
    editor.settle("the volume shows", |editor| {
        editor.shown(ENTRIES).contains("Volume 0: Music -3 dB")
    });

    type_into(&mut editor, WEIGHT, "0.25");
    type_into(&mut editor, LAYERS, &format!("{MATERIAL_PATH}=1"));
    click(&mut editor, AUDITION);
    editor.settle("the audition reads", |editor| {
        editor.shown(RESULT).starts_with("Music: ")
    });
    let shown = editor.shown(RESULT);
    let db: f32 = shown
        .strip_prefix("Music: ")
        .and_then(|rest| rest.strip_suffix(" dB"))
        .and_then(|number| number.parse().ok())
        .unwrap_or_else(|| panic!("{shown}"));
    assert!((db + 9.75).abs() < 0.05, "{shown}");

    // What it said is of the text it heard, and an edit retires it.
    type_into(&mut editor, VOLUME, "-9");
    click(&mut editor, SET_VOLUME);
    editor.settle("the old reading goes", |editor| {
        editor.shown(RESULT).is_empty()
    });

    type_into(&mut editor, LAYERS, "assets/audio/nothing.acaciadata=1");
    click(&mut editor, AUDITION);
    editor.settle("a missing layer is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("No asset is at")
    });
    editor.stop();
}

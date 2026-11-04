//! The MIDI Sampler window in the running editor: the document it writes, the
//! standard import of it, and the notes the runtime's sampler reports while the
//! window plays it. How those notes sound is proved beside the rig.

use acacia_audio_editor::document::parse_document;
use acacia_audio_editor::media::midi::MidiSamplerDocument;
use acacia_audio_editor::preview::{PreviewOutput, set_preview_output};

use super::{bound, click, type_into};
use crate::audio_documents::Documents;
use crate::*;

const WINDOW: &str = "acacia-audio.midi-sampler";
const DOCUMENT: &str = "assets/audio/Piano.acaciadata";
const TONE: &str = "assets/tone.wav";
const TONE_REFERENCE: &str = "project://assets/tone.wav";
const TONE_FRAMES: u32 = 4_800;
const SAVE: &str = "audio-doc-save";
const STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";

/// A mono 16-bit file at half scale, for as long as a tenth of a second.
pub(super) fn tone() -> Vec<u8> {
    let data = TONE_FRAMES * 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&48_000_u32.to_le_bytes());
    bytes.extend_from_slice(&96_000_u32.to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for _ in 0..TONE_FRAMES {
        bytes.extend_from_slice(&16_384_i16.to_le_bytes());
    }
    bytes
}

fn on_disk(editor: &Documents) -> String {
    std::fs::read_to_string(editor.project.path().join(DOCUMENT)).unwrap_or_default()
}

fn open_document(editor: &mut Documents) {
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
                .find(|asset| asset.path == DOCUMENT)
                .cloned()
                .ok_or_else(|| format!("no asset at {DOCUMENT}"))?;
            services.open_asset_in_extension_window(&asset)
        })
        .unwrap();
    assert_eq!(opened, Ok(true));
    run_until_idle(&mut editor.app);
}

/// The window with a new document open, on a tone the project has imported.
fn with_new_document() -> Documents {
    let mut editor = Documents::package_window(WINDOW, |_| {});
    editor
        .thread
        .handle()
        .with_services(|_| set_preview_output(PreviewOutput::Manual))
        .unwrap();
    std::fs::write(editor.project.path().join(TONE), tone()).unwrap();
    editor
        .thread
        .handle()
        .with_session(|session| {
            assert!(session.register_asset(TONE).is_success());
            assert!(session.refresh_assets().is_success());
            let imported = session.import_asset(TONE);
            assert!(imported.is_success(), "{imported:?}");
        })
        .unwrap();
    editor.settle("the window opens on its home", |editor| {
        super::canvas(editor, "midi-new").is_some()
    });
    type_into(&mut editor, "midi-new-name", "Piano");
    click(&mut editor, "midi-new");
    editor.settle("the document opens", |editor| {
        editor.shown("midi-name") == "Piano"
    });
    editor
}

/// Point the document at the tone, held for as long as a note is.
fn author_tone(editor: &mut Documents) {
    type_into(editor, "midi-samples", TONE_REFERENCE);
    type_into(editor, "midi-sample-loop", &format!("0, {TONE_FRAMES}"));
    click(editor, SAVE);
    editor.settle("the document saves", |editor| {
        !on_disk(editor).is_empty() && editor.shown(STATUS) == "Saved"
    });
}

fn settle_notes(editor: &mut Documents, notes: u32) {
    let expected = format!("{notes} notes sounding");
    editor.settle(
        &format!("{expected}: {}", bound(editor, "midi-message")),
        |editor| bound(editor, "midi-notes").starts_with(&expected),
    );
}

fn settle_message(editor: &mut Documents, what: &str) {
    editor.settle(&format!("the message mentions {what}"), |editor| {
        bound(editor, "midi-message").contains(what)
    });
}

fn load(editor: &mut Documents) {
    click(editor, "midi-load");
    editor.settle("the sampler loads", |editor| {
        bound(editor, "midi-state").starts_with("Playing on Master: 1 samples, 1 instruments")
    });
}

#[test]
fn a_sampler_is_authored_saved_and_imported_as_a_standard_asset() {
    let _turn = managed_session_turn();
    let mut editor = with_new_document();
    assert!(on_disk(&editor).starts_with("type = \"acacia.audio.midisampler\"\n"));
    assert_eq!(editor.shown("midi-bus"), "Master");
    assert_eq!(editor.shown("midi-voices"), "32");
    assert_eq!(editor.shown("midi-drum-channels"), "10");
    assert_eq!(editor.shown("midi-instrument-at"), "Instrument 1 of 1");
    assert_eq!(editor.shown("midi-region-at"), "Region 1 of 1");

    // A sample the project does not have holds the save back.
    type_into(&mut editor, "midi-samples", "project://assets/missing.wav");
    click(&mut editor, SAVE);
    editor.settle("the save is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("missing.wav")
    });
    assert!(!on_disk(&editor).contains("missing.wav"));

    // A field that is no number says so, and changes nothing.
    type_into(&mut editor, "midi-samples", TONE_REFERENCE);
    type_into(&mut editor, "midi-voices", "lots");
    editor.settle("the field is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("'lots'")
    });

    type_into(&mut editor, "midi-voices", "8");
    type_into(&mut editor, "midi-drum-channels", "10, 11");
    type_into(&mut editor, "midi-keys", "48-72");
    type_into(&mut editor, "midi-root", "60");
    type_into(
        &mut editor,
        "midi-sample-loop",
        &format!("0, {TONE_FRAMES}"),
    );
    click(&mut editor, "midi-instrument-add");
    editor.settle("the instrument is added", |editor| {
        editor.shown("midi-instrument-at") == "Instrument 2 of 2"
    });
    type_into(&mut editor, "midi-instrument-program", "5");
    type_into(&mut editor, "midi-instrument-name", "Strings");
    click(&mut editor, "midi-drums");
    editor.settle("the instrument takes the drums", |editor| {
        editor.shown("midi-drums-state") == "on"
    });
    click(&mut editor, SAVE);
    editor.settle("the document saves", |editor| {
        on_disk(editor).contains("Strings") && editor.shown(STATUS) == "Saved"
    });

    let text = on_disk(&editor);
    let document: MidiSamplerDocument = parse_document(&text).unwrap();
    assert_eq!(document.samples, [TONE_REFERENCE]);
    assert_eq!(document.sampler.max_voices, 8);
    assert_eq!(document.sampler.drum_channels, (1 << 9) | (1 << 10));
    assert_eq!(document.instruments.len(), 2);
    assert_eq!(document.instruments[0].regions[0].keys.low, 48);
    assert_eq!(document.instruments[0].regions[0].keys.high, 72);
    assert_eq!(document.instruments[1].program, 5);
    assert_eq!(document.instruments[1].name, "Strings");
    assert!(document.instruments[1].drums);
    assert!(text.starts_with("type = \"acacia.audio.midisampler\"\n"));

    // The unsaved edit is the first thing undo takes, and reload takes it too.
    type_into(&mut editor, "midi-voices", "16");
    editor.settle("the edit is unsaved", |editor| {
        editor.shown(STATUS) == "Unsaved changes" && editor.shown("midi-voices") == "16"
    });
    click(&mut editor, "audio-doc-undo");
    editor.settle("the edit is undone", |editor| {
        editor.shown(STATUS) == "Saved" && editor.shown("midi-voices") == "8"
    });
    type_into(&mut editor, "midi-voices", "16");
    click(&mut editor, "audio-doc-reload");
    editor.settle("the file comes back", |editor| {
        editor.shown(STATUS) == "Saved" && editor.shown("midi-voices") == "8"
    });
    assert_eq!(on_disk(&editor), text);

    // Then the saves, which undo and redo walk through the fields and the file.
    type_into(&mut editor, "midi-voices", "16");
    click(&mut editor, SAVE);
    editor.settle("the next save lands", |editor| {
        editor.shown(STATUS) == "Saved" && on_disk(editor) != text
    });
    click(&mut editor, "audio-doc-undo");
    editor.settle("undo takes it back", |editor| {
        editor.shown("midi-voices") == "8" && on_disk(editor) == text
    });
    click(&mut editor, "audio-doc-redo");
    editor.settle("redo brings it forward", |editor| {
        editor.shown("midi-voices") == "16" && on_disk(editor) != text
    });

    // The standard pipeline bakes it, having never heard of this type.
    editor
        .thread
        .handle()
        .with_session(|session| {
            let imported = session.import_asset(DOCUMENT);
            assert!(imported.is_success(), "{imported:?}");
        })
        .unwrap();
    editor.stop();
}

#[test]
fn the_window_plays_the_document_and_lets_go_when_it_closes() {
    let _turn = managed_session_turn();
    let mut editor = with_new_document();

    // Opening a document plays nothing, and neither do the keys until it loads.
    assert_eq!(bound(&editor, "midi-state"), "Not loaded.");
    click(&mut editor, "midi-note-on");
    settle_message(&mut editor, "Load the sampler");

    author_tone(&mut editor);
    load(&mut editor);
    settle_notes(&mut editor, 0);

    click(&mut editor, "midi-note-on");
    settle_notes(&mut editor, 1);
    type_into(&mut editor, "midi-key", "64");
    click(&mut editor, "midi-note-on");
    settle_notes(&mut editor, 2);
    click(&mut editor, "midi-note-off");
    settle_notes(&mut editor, 1);
    type_into(&mut editor, "midi-key", "");
    click(&mut editor, "midi-note-off");
    settle_notes(&mut editor, 0);

    // The pedal holds a note past its off until it lifts.
    click(&mut editor, "midi-pedal-down");
    click(&mut editor, "midi-note-on");
    settle_notes(&mut editor, 1);
    click(&mut editor, "midi-note-off");
    editor.settle("the note off lands", |editor| {
        bound(editor, "midi-counters").starts_with("Messages: 7.")
    });
    assert!(bound(&editor, "midi-notes").starts_with("1 notes sounding"));
    click(&mut editor, "midi-pedal-up");
    settle_notes(&mut editor, 0);

    // A channel out of range says so and sends nothing.
    type_into(&mut editor, "midi-channel", "17");
    click(&mut editor, "midi-note-on");
    settle_message(&mut editor, "'17'");
    type_into(&mut editor, "midi-channel", "");

    // There is no input to route from until one is chosen.
    click(&mut editor, "midi-route");
    settle_message(&mut editor, "Choose a MIDI input");

    // Closing the audition lets go of the note it holds.
    click(&mut editor, "midi-note-on");
    settle_notes(&mut editor, 1);
    click(&mut editor, "midi-close");
    editor.settle("the audition closes", |editor| {
        bound(editor, "midi-state") == "Not loaded."
    });
    assert_eq!(bound(&editor, "midi-notes"), "");

    // So does the document closing.
    load(&mut editor);
    click(&mut editor, "midi-note-on");
    settle_notes(&mut editor, 1);
    click(&mut editor, "audio-doc-close");
    editor.settle("the home comes back", |editor| {
        super::canvas(editor, "midi-new").is_some()
    });
    open_document(&mut editor);
    editor.settle("the document comes back unplayed", |editor| {
        editor.shown("midi-name") == "Piano" && bound(editor, "midi-state") == "Not loaded."
    });

    // The window closing with a note held stops the rig under it.
    load(&mut editor);
    click(&mut editor, "midi-note-on");
    settle_notes(&mut editor, 1);
    editor.stop();
}

#[test]
fn the_window_renders_the_same_samples_for_the_same_document() {
    let _turn = managed_session_turn();
    let mut editor = with_new_document();
    author_tone(&mut editor);
    let render = |editor: &mut Documents, seconds: &str, frames: u32, after: &str| {
        type_into(editor, "midi-render-seconds", seconds);
        click(editor, "midi-render");
        let expected = format!("Rendered {frames} frames");
        editor.settle(&expected.clone(), |editor| {
            let state = bound(editor, "midi-render-state");
            state.starts_with(&expected) && state != after
        });
        bound(editor, "midi-render-state")
    };
    let first = render(&mut editor, "0.1", 4_800, "");
    assert!(!first.contains("peak 0.000"), "{first}");

    // A length between the two shows the repeat is a render of its own.
    let longer = render(&mut editor, "0.2", 9_600, "");
    assert_eq!(render(&mut editor, "0.1", 4_800, &longer), first);

    // A change to the document reaches the render.
    type_into(&mut editor, "midi-gain", "-12");
    let quieter = render(&mut editor, "0.1", 4_800, &first);
    assert_ne!(quieter, first);

    type_into(&mut editor, "midi-render-seconds", "never");
    click(&mut editor, "midi-render");
    settle_message(&mut editor, "'never'");
    editor.stop();
}

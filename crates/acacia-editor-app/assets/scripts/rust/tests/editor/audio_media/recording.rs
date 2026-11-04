//! The Audio Recording window in the running editor, with no device: what its
//! buttons do, and what comes into the project.

use std::path::{Path, PathBuf};

use acacia_audio_editor::preview::{PreviewOutput, set_preview_output};

use super::midi::tone;
use super::{bound, click, type_into};
use crate::audio_documents::Documents;
use crate::*;

const WINDOW: &str = "acacia-audio.recording";
const TONE: &str = "assets/tone.wav";
const RECORDINGS: &str = "assets/audio/recordings";

fn window() -> Documents {
    let editor = Documents::package_window(WINDOW, |_| {});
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
    editor.shown("record-start");
    editor
}

/// The project's clips come in order, and the fixture's own comes first.
fn choose_tone(editor: &mut Documents) {
    click(editor, "record-clip-next");
    editor.settle("the first clip is chosen", |editor| {
        bound(editor, "record-clip") == "assets/step.wav"
    });
    click(editor, "record-clip-next");
    editor.settle("the next clip is chosen", |editor| {
        bound(editor, "record-clip") == TONE
    });
}

fn settle_state(editor: &mut Documents, start: &str) {
    editor.settle(&format!("the state says {start}"), |editor| {
        bound(editor, "record-state").starts_with(start)
    });
}

fn settle_message(editor: &mut Documents, what: &str) {
    editor.settle(&format!("the message mentions {what}"), |editor| {
        bound(editor, "record-message").contains(what)
    });
}

fn settle_result(editor: &mut Documents, what: &str) -> String {
    editor.settle(&format!("the result mentions {what}"), |editor| {
        bound(editor, "record-result").contains(what)
    });
    bound(editor, "record-result")
}

fn frames_of(result: &str) -> u64 {
    let (_, rest) = result.split_once(": ").unwrap();
    rest.split_once(" frames").unwrap().0.parse().unwrap()
}

fn imported(editor: &Documents, path: &str) -> bool {
    let path = path.to_owned();
    editor
        .thread
        .handle()
        .with_services(move |services| {
            let session = services.session().borrow();
            let snapshot = session.snapshot();
            Ok::<_, String>(snapshot.assets.iter().any(|asset| asset.path == path))
        })
        .unwrap()
        .unwrap()
}

/// The take reaches the catalog through the background import of what the
/// window wrote, after the window has said so.
fn settle_imported(editor: &mut Documents, path: &str) {
    editor.settle(&format!("{path} is in the catalog"), |editor| {
        imported(editor, path)
    });
}

#[derive(Debug, PartialEq)]
struct Header {
    channels: u16,
    rate: u32,
    bits: u16,
    float: bool,
    frames: u64,
}

/// The fields of the file the runtime's capture writes.
fn header(file: &Path) -> Header {
    let bytes = std::fs::read(file).unwrap();
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!(&bytes[60..64], b"data");
    let channels = u16_at(22);
    let bits = u16_at(34);
    Header {
        channels,
        rate: u32_at(24),
        bits,
        float: u16_at(44) == 3,
        frames: u64::from(u32_at(64)) / u64::from(channels * bits / 8),
    }
}

#[test]
fn a_recording_comes_into_the_project_through_the_importer() {
    let _turn = managed_session_turn();
    let mut editor = window();
    settle_state(&mut editor, "Not recording.");
    assert_eq!(bound(&editor, "record-bus"), "Master");
    assert_eq!(bound(&editor, "record-format"), "16-bit PCM");

    click(&mut editor, "record-start");
    settle_message(&mut editor, "Choose a clip first");

    choose_tone(&mut editor);
    click(&mut editor, "record-start");
    settle_state(&mut editor, "Recording Master");
    click(&mut editor, "record-pause");
    settle_state(&mut editor, "Paused on Master");
    click(&mut editor, "record-resume");
    settle_state(&mut editor, "Recording Master");
    editor.settle("frames come in", |editor| {
        bound(editor, "record-counters").contains("Dropped: 0 frames")
            && !bound(editor, "record-state").contains(": 0 frames")
    });
    click(&mut editor, "record-stop");

    let path = format!("{RECORDINGS}/take.wav");
    let result = settle_result(&mut editor, "imported");
    assert!(result.starts_with(&path), "{result}");
    assert_eq!(bound(&editor, "record-state"), "Not recording.");
    settle_imported(&mut editor, &path);
    let file = header(&editor.project.path().join(&path));
    assert!(file.frames > 0);
    assert_eq!(file.frames, frames_of(&result));
    assert_eq!((file.rate, file.bits, file.float), (48_000, 16, false));
    editor.stop();
}

#[test]
fn an_export_reproduces_what_the_window_chose_and_replaces_nothing() {
    let _turn = managed_session_turn();
    let mut editor = window();
    choose_tone(&mut editor);
    click(&mut editor, "record-format-next");
    editor.settle("the format moves on", |editor| {
        bound(editor, "record-format") == "32-bit float"
    });
    type_into(&mut editor, "record-name", "mix");
    type_into(&mut editor, "record-seconds", "0.5");

    click(&mut editor, "record-export");

    let first = format!("{RECORDINGS}/mix.wav");
    let result = settle_result(&mut editor, &first);
    assert_eq!(result, format!("{first}: 24000 frames, imported."));
    settle_imported(&mut editor, &first);
    let root = editor.project.path().to_owned();
    assert_eq!(
        header(&root.join(&first)),
        Header {
            channels: 2,
            rate: 48_000,
            bits: 32,
            float: true,
            frames: 24_000,
        }
    );

    click(&mut editor, "record-export");

    let second = format!("{RECORDINGS}/mix-2.wav");
    settle_result(&mut editor, &second);
    settle_imported(&mut editor, &second);
    assert_eq!(
        std::fs::read(root.join(&first)).unwrap(),
        std::fs::read(root.join(&second)).unwrap(),
        "the same choices come out the same"
    );

    type_into(&mut editor, "record-seconds", "soon");
    click(&mut editor, "record-export");
    settle_message(&mut editor, "'soon'");
    type_into(&mut editor, "record-seconds", "");
    type_into(&mut editor, "record-name", "../up");
    click(&mut editor, "record-export");
    settle_message(&mut editor, "not a take name");
    editor.stop();
}

#[test]
fn cancelling_keeps_nothing_in_the_project() {
    let _turn = managed_session_turn();
    let mut editor = window();
    choose_tone(&mut editor);
    click(&mut editor, "record-start");
    settle_state(&mut editor, "Recording Master");

    click(&mut editor, "record-cancel");

    settle_message(&mut editor, "Cancelled. Nothing was kept.");
    assert_eq!(bound(&editor, "record-state"), "Not recording.");
    assert_eq!(bound(&editor, "record-result"), "");
    assert!(!editor.project.path().join(RECORDINGS).exists());
    editor.stop();
}

#[test]
fn a_take_the_project_will_not_hold_stays_where_it_was_written() {
    let _turn = managed_session_turn();
    let mut editor = window();
    let root = editor.project.path().to_owned();
    std::fs::create_dir_all(root.join("assets/audio")).unwrap();
    std::fs::write(root.join(RECORDINGS), b"a file in the way").unwrap();
    choose_tone(&mut editor);
    type_into(&mut editor, "record-seconds", "0.25");

    click(&mut editor, "record-export");

    let result = settle_result(&mut editor, "could not be imported");
    let (_, kept) = result.split_once("It is kept at ").unwrap();
    let kept = PathBuf::from(kept);
    assert_eq!(header(&kept).frames, 12_000);
    std::fs::remove_file(&kept).unwrap();
    assert_eq!(
        std::fs::read(root.join(RECORDINGS)).unwrap(),
        b"a file in the way"
    );
    editor.stop();
}

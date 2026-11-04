//! The Audio Input window in the running editor. Previews render by hand here,
//! so the real input refuses to open: what is proved is the wiring from the
//! document to the runtime's refusal, and that nothing opens by itself.

use acacia_audio_editor::preview::{PreviewOutput, set_preview_output};

use super::{bound, click, type_into};
use crate::audio_documents::Documents;
use crate::*;

const WINDOW: &str = "acacia-audio.audio-input";

fn settle_message(editor: &mut Documents, what: &str) -> String {
    editor.settle(&format!("the input message mentions {what}"), |editor| {
        bound(editor, "input-message").contains(what)
    });
    bound(editor, "input-message")
}

#[test]
fn the_input_window_opens_nothing_and_shows_the_runtimes_refusal() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(WINDOW, |_| {});
    editor
        .thread
        .handle()
        .with_services(|_| set_preview_output(PreviewOutput::Manual))
        .unwrap();
    editor.shown("input-start");
    editor.settle("the window reports", |editor| {
        bound(editor, "input-permission").starts_with("Microphone:")
    });
    assert_eq!(bound(&editor, "input-state"), "Not capturing.");
    assert_eq!(bound(&editor, "input-monitor"), "Monitor off.");
    assert!(bound(&editor, "input-processing").contains("echo cancellation"));
    assert_eq!(bound(&editor, "input-bus"), "Master");

    click(&mut editor, "input-monitor-start");
    settle_message(&mut editor, "Start the capture");
    click(&mut editor, "input-record-format-next");
    editor.settle("the recording format moves on", |editor| {
        bound(editor, "input-record-format") == "32-bit float"
    });
    type_into(&mut editor, "input-record-name", "../up");
    click(&mut editor, "input-record");
    settle_message(&mut editor, "not a take name");
    type_into(&mut editor, "input-record-name", "");
    click(&mut editor, "input-record");
    settle_message(&mut editor, "Start the capture first");
    assert_eq!(bound(&editor, "input-record-state"), "Not recording.");

    type_into(&mut editor, "input-rate", "soon");
    click(&mut editor, "input-start");
    settle_message(&mut editor, "'soon'");
    type_into(&mut editor, "input-rate", "");

    click(&mut editor, "input-echo-next");
    editor.settle("the echo mode moves on", |editor| {
        bound(editor, "input-echo") == "on if it can be"
    });
    click(&mut editor, "input-echo-next");
    click(&mut editor, "input-echo-next");
    click(&mut editor, "input-echo-next");
    editor.settle("the echo mode comes round", |editor| {
        bound(editor, "input-echo") == "off if it can be"
    });

    click(&mut editor, "input-start");
    let expected = if bound(&editor, "input-permission").contains("allowed") {
        "manual rendering"
    } else {
        "icrophone"
    };
    settle_message(&mut editor, expected);
    assert_eq!(bound(&editor, "input-state"), "Not capturing.");
    editor.stop();
}

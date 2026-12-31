//! A programmer instrument: the panel's own audition plays the clip bound in it
//! on the session's preview output, and the saved file asks a game for its sound
//! and plays what the game answers with.

use acacia_audio::{EventState, Quantization};
use acacia_audio_session_editor::output::{PreviewOutput, set_preview_output};

use super::stage::{Stage, assert_holds, assert_level, tone};
use super::*;

const STATUS_LINE: &str = "programmer-status";
const STEP_PATH: &str = "assets/step.wav";
const STEP: &str = "project://assets/step.wav";
const DRONE_PATH: &str = "assets/drone.wav";
const DRONE: &str = "project://assets/drone.wav";

#[test]
fn the_programmer_panel_plays_its_clip_and_the_saved_file_plays_what_a_game_answers() {
    const LEVEL: f32 = 0.5;
    const LENGTH: usize = 4_800;
    let _turn = managed_session_turn();
    let mut editor = Documents::window_on(AUDIO_WINDOW, |project| {
        // The panel shows an audition only while it lasts, so what is read as
        // playing outlasts any wait, and what is read as ended is short.
        std::fs::write(project.join(DRONE_PATH), tone(LEVEL, 1_440_000)).unwrap();
        std::fs::write(project.join(STEP_PATH), tone(LEVEL, 12_000)).unwrap();
    });
    let set_output = |editor: &Documents, output| {
        editor
            .thread
            .handle()
            .with_services(move |_| set_preview_output(output))
            .unwrap();
    };
    set_output(&editor, PreviewOutput::Manual);
    editor.open_asset(EVENT_PATH);
    editor.choose_panel("Instrument");
    editor.settle("the panel presents the instrument", |editor| {
        editor.shown("instrument-kind") == "single"
    });
    editor.click("instrument-kind-programmer");
    editor.settle("the kind changes", |editor| {
        editor.shown("instrument-kind") == "programmer"
    });

    // The panel's Play answers the request with the clip bound in it, and ends
    // with it, on the output this session's previews render to.
    editor.type_into("programmer-preview-clip", DRONE);
    editor.click("programmer-preview");
    editor.settle("the bound clip plays", |editor| {
        editor.shown(STATUS_LINE) == "Playing the bound clip."
    });
    editor.type_into("programmer-preview-clip", STEP);
    editor.click("programmer-preview");
    editor.settle("the audition ends with its clip", |editor| {
        editor.shown(STATUS_LINE) == "Ended."
    });

    // An output that cannot open is said, and the audition still runs its course.
    set_output(&editor, PreviewOutput::Unavailable);
    editor.type_into("programmer-preview-clip", DRONE);
    editor.click("programmer-preview");
    editor.settle("the panel says it has nowhere to be heard", |editor| {
        editor
            .shown(STATUS_LINE)
            .starts_with("Playing the bound clip silently:")
    });
    editor.type_into("programmer-preview-clip", STEP);
    editor.click("programmer-preview");
    editor.settle("the silent audition ends too, and still says why", |editor| {
        editor.shown(STATUS_LINE).starts_with("Ended. Nothing could be heard: ")
    });

    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");
    let saved = editor.disk(EVENT_PATH);
    editor.stop();

    // The file holds no sound: it stays silent until the game answers it.
    let mut stage = Stage::new();
    stage.sound("line", &tone(LEVEL, LENGTH as u32));
    let id = stage.create(&saved);
    stage.events().start(id, Quantization::Immediate).unwrap();
    stage.await_programmer_request(id);
    let waiting = stage.play(1_024);
    assert_holds(&waiting, 0..waiting.len(), 0.0, "a request not answered");
    assert_eq!(stage.events().state(id), EventState::Playing);
    assert!(stage.voices().is_empty(), "{:?}", stage.voices());

    stage.answer_programmer(id, "line");
    stage.settle_voices(1);
    assert_level(stage.rest(1_024), LEVEL, "the answer");

    // It ends with the sound it was answered with.
    let rest = stage.play(LENGTH);
    assert_level(*rest.last().unwrap(), 0.0, "past the end of the answer");
    stage.settle_voices(0);
    assert_eq!(stage.events().state(id), EventState::Stopped);
}

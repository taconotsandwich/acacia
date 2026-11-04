//! A multi instrument's sequence through its panel, into a real document.

use super::*;

const MODE: &str = "sequence-mode";
const MULTI: &str = r#"# Steps in order.
type = "acacia.audio.audioevent"
name = "steps"
bus = "Master"
priority = 128
max_instances = 32
stealing = "oldest"

[instrument]
type = "multi"
clips = ["project://assets/step.wav"]
selection = "random"
"#;

#[test]
fn a_sequence_saves_through_its_panel_as_the_runtime_spells_it() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.write_project_file(EVENT_PATH, MULTI);
    editor.open_asset(EVENT_PATH);
    editor.open_panel(MODE);
    editor.settle("the panel reads the instrument", |editor| {
        editor.shown(MODE) == "off"
    });

    editor.click("sequence-continuous");
    editor.settle("the mode changes", |editor| {
        editor.shown(MODE).starts_with("continuous")
    });
    editor.type_into("sequence-loop-count", "3");
    editor.type_into("sequence-crossfade", "0.5 s_curve");
    editor.settle_status("Unsaved changes");
    editor.click(SAVE);
    editor.settle_status("Saved");

    let saved = editor.disk(EVENT_PATH);
    assert!(saved.starts_with("# Steps in order.\n"), "{saved}");
    for part in [
        "selection = \"sequential\"",
        "mode = \"continuous\"",
        "loop_count = 3",
        "seconds = 0.5",
        "shape = \"s_curve\"",
    ] {
        assert!(saved.contains(part), "{part} in {saved}");
    }
    editor.stop();
}

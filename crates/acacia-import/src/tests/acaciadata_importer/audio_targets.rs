//! A stinger or dialogue line, which the runtime starts as an event, held to
//! what the document it names imported to.

use super::audio_project::Project;
use super::*;

const SNAPSHOT: &str = "type = \"acacia.audio.audiosnapshot\"\nname = \"muffled\"\npriority = 3\n";

const LINE: &str = "type = \"acacia.audio.audioevent\"\nname = \"line\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\ntype = \"programmer\"\nname = \"line\"\n";

/// An event whose timeline stinger plays `target`.
fn stinger(target: &str) -> String {
    format!(
        "{LINE}\n[[timeline.stingers.entries]]\ntrigger = \"hit\"\nevent = \"project://assets/{target}\"\n"
    )
}

/// A dialogue event whose line and fallback are `line` and `fallback`.
fn dialogue(line: &str, fallback: &str) -> String {
    format!(
        "type = \"acacia.audio.audioevent\"\nname = \"scene\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"oldest\"\n\n[[parameters]]\nname = \"speaker\"\n\n[parameters.kind]\ntype = \"labeled\"\nlabels = [\"hero\"]\ndefault = 0\n\n[instrument]\ntype = \"dialogue\"\narguments = [\"speaker\"]\nfallback = \"project://assets/{fallback}\"\n\n[[instrument.entries]]\npath = [\"hero\"]\nevent = \"project://assets/{line}\"\n"
    )
}

/// The import of `text` as `name`, in a project that also holds a snapshot,
/// an event and a clip, each imported.
fn import(name: &str, text: &str) -> Result<Vec<u8>, AssetRegistryError> {
    let mut project = Project::new([
        (name, text),
        ("muffled.acaciadata", SNAPSHOT),
        ("line.acaciadata", LINE),
    ]);
    project.imported(
        "step.wav",
        b"RIFF a clip's object, which no event loader reads",
    );
    project.import("muffled.acaciadata").unwrap();
    project.import("line.acaciadata").unwrap();
    project.import(name)
}

fn refusal(name: &str, text: &str) -> (String, String) {
    let error = import(name, text).unwrap_err();
    let field = error.import_field().unwrap_or_default().to_owned();
    (field, error.to_string())
}

#[test]
fn a_stinger_that_plays_no_event_is_refused_on_its_field() {
    for target in ["step.wav", "muffled.acaciadata"] {
        let (field, message) = refusal("score.acaciadata", &stinger(target));
        assert_eq!(field, "timeline.stingers.entries[0].event", "{message}");
        assert!(
            message.contains(&format!(
                "'project://assets/{target}' is not an event: it does not read as an audio event, and a stinger plays only an event"
            )),
            "{message}"
        );
    }
}

#[test]
fn a_dialogue_line_that_is_no_event_is_refused_wherever_it_stands() {
    for (text, field) in [
        (
            dialogue("step.wav", "line.acaciadata"),
            "instrument.entries[0].event",
        ),
        (
            dialogue("line.acaciadata", "muffled.acaciadata"),
            "instrument.fallback",
        ),
    ] {
        let (found, message) = refusal("scene.acaciadata", &text);
        assert_eq!(found, field, "{message}");
        assert!(
            message.contains(
                "is not an event: it does not read as an audio event, and a dialogue line plays only an event"
            ),
            "{message}"
        );
    }
}

#[test]
fn stingers_and_lines_that_play_events_import() {
    import("score.acaciadata", &stinger("line.acaciadata")).unwrap();
    import(
        "scene.acaciadata",
        &dialogue("line.acaciadata", "line.acaciadata"),
    )
    .unwrap();
}

#[test]
fn a_target_not_imported_yet_is_left_to_its_own_import() {
    let text = stinger("later.acaciadata");
    let mut project = Project::new([
        ("score.acaciadata", text.as_str()),
        ("later.acaciadata", SNAPSHOT),
    ]);
    project.import("score.acaciadata").unwrap();
}

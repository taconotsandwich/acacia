use acacia_editor_protocol::routes::api;
use acacia_editor_rs::json;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

use super::*;
use crate::tests::Editor;

const EVENT: &str = r#"type = "acacia.audio.audioevent"
name = "step"
bus = "Master"
priority = 128
max_instances = 4
stealing = "oldest"

[instrument]
type = "programmer"
name = "step"
"#;
const STATE_GROUP: &str = r#"type = "acacia.audio.audiostategroup"
name = "weather"
default_state = "sun"

[[states]]
name = "sun"

[[states]]
name = "rain"
"#;
const BROKEN: &str = "type = \"acacia.audio.audioevent\"\nname = \n";

/// The project's assets: id, path and source.
const ASSETS: [(&str, &str, &str); 4] = [
    ("step", "assets/audio/step.acaciadata", EVENT),
    ("weather", "assets/audio/weather.acaciadata", STATE_GROUP),
    ("broken", "assets/audio/broken.acaciadata", BROKEN),
    ("clip", "assets/audio/step.wav", "RIFF"),
];

fn source(id: &str) -> Result<&'static str, String> {
    ASSETS
        .iter()
        .find(|(known, ..)| *known == id)
        .map(|(.., text)| *text)
        .ok_or_else(|| format!("No asset '{id}'"))
}

#[test]
fn the_project_documents_are_read_by_their_data_type() {
    let editor = Editor::new(|route, arguments| match route {
        api::EDITOR_SESSION_ASSETS_SEARCH => Ok(json!({
            "assets": ASSETS
                .iter()
                .map(|(id, path, _)| json!({ "id": id, "name": id, "path": path }))
                .collect::<Vec<_>>(),
        })),
        api::EDITOR_SESSION_ASSETS_READ_BYTES => {
            source(arguments["id"].as_str().unwrap_or_default()).map(|text| json!(BASE64.encode(text)))
        }
        api::EDITOR_SESSION_ASSETS_GET_SOURCE_REVISION => Ok(json!("r1")),
        _ => Err(format!("No route '{route}' in this editor")),
    });
    let documents = editor.inside(|| project_documents().unwrap());

    let events: Vec<_> = documents.events.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(events, ["assets/audio/step.acaciadata"]);
    assert_eq!(documents.state_groups.len(), 1);
    let (path, group) = &documents.state_groups[0];
    assert_eq!(path, "assets/audio/weather.acaciadata");
    assert_eq!(group.states.len(), 2);
    assert_eq!(documents.unreadable.len(), 1, "{:?}", documents.unreadable);
    assert!(
        documents.unreadable[0].starts_with("assets/audio/broken.acaciadata: "),
        "{:?}",
        documents.unreadable
    );
}

//! The editor session's link to the Play inspection host.

use acacia_editor_protocol::routes::api;
use acacia_editor_rs::json;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::*;
use crate::tests::Editor;

/// Answered edits the link remembers.
const KEPT_ANSWERS: usize = 256;

/// An editor playing a game whose audio inspects as `audio` and that has gone
/// by the time an edit reaches it.
fn playing(audio: &Audio) -> Editor {
    let record = audio.record();
    let inspection = json!({
        "status": "ok",
        "records": [{
            "execution": record.identity.execution,
            "payload": STANDARD.encode(&record.payload),
        }],
    });
    let session = PlaySessionId::fresh().to_string();
    Editor::new(move |route, _| match route {
        api::EDITOR_APPLICATION_PLAY_MODE_STATE => Ok(json!("Playing")),
        api::EDITOR_APPLICATION_PLAY_INSPECTION_SESSION => Ok(json!({ "session": session })),
        api::EDITOR_APPLICATION_PLAY_INSPECT => Ok(inspection.clone()),
        api::EDITOR_APPLICATION_PLAY_INSPECTION_COMMAND => Err("The game has gone".into()),
        _ => Err(format!("No route '{route}' in this editor")),
    })
}

#[test]
fn the_link_remembers_its_newest_answers() {
    let editor = playing(&Audio::with_queue(16));
    editor.inside(|| {
        let link = LiveLink::shared().unwrap();
        link.update();
        assert!(link.observation().is_some(), "{:?}", link.status());

        let sent: Vec<_> = (0..=KEPT_ANSWERS).map(|_| link.send(volume()).unwrap()).collect();
        assert!(link.command(sent[0]).is_none(), "The oldest answer is still kept");
        for id in &sent[1..] {
            assert!(
                matches!(link.command(*id), Some(LiveCommandState::Lost { .. })),
                "{:?}",
                link.command(*id)
            );
        }
    });
}

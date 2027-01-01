use acacia_audio_session_editor::document::parse_document;

use super::*;
use crate::editor::{Assets, Editor};
use crate::event::event_template;

/// A rename saves every document it staged, and counts each one written.
#[test]
fn saving_staged_documents_writes_and_counts_each() {
    let assets = Assets::default().with("step", "assets/audio/step.acaciadata", &event_template("step"));
    let editor = Editor::over(&assets);
    let (saved, written) = editor.inside(|| {
        let mut document = DocumentSession::open_asset("step", "assets/audio/step.acaciadata").unwrap();
        document
            .stage(|event: &mut AudioEventDefinition| event.priority = acacia_audio::AudioPriority::new(64))
            .unwrap();
        let mut written = 0;
        let saved = save_all(&mut [document], "Rename Game Sync", &mut written);
        (saved, written)
    });
    assert_eq!(saved, Ok(()));
    assert_eq!(written, 1);
    let event: AudioEventDefinition = parse_document(&assets.text("step")).unwrap();
    assert_eq!(event.priority, acacia_audio::AudioPriority::new(64));
}

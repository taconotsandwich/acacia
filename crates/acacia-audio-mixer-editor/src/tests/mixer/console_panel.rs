//! What the console page reads off the actions a fader sends.

use acacia_editor_rs::ui::presentation::UIActionEvent;
use acacia_editor_rs::ui::{
    UIActionBatch, UIActionCursor, UIActionModifiers, UIActionPayload, UIActionPayloadData, UIElementId, UIEventId,
    UIEventPhase, UIMessage, UIMessageRootKind, UIMessageWriter, UIOptionActionReadError, UIValue, UIValueData,
};

use super::action_number;

/// A batch of one change action carrying `payload`.
fn batch(payload: UIActionPayloadData) -> Vec<u8> {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
    let event = acacia_editor_rs::ui::UIActionEvent::new(
        1,
        1,
        1,
        UIElementId::new(1, 1),
        UIEventId::Change.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(payload),
    )
    .unwrap();
    let events = writer.push_list(&[event]).unwrap();
    writer
        .finish(&UIActionBatch {
            first_cursor: UIActionCursor::new(0),
            next_cursor: UIActionCursor::new(1),
            error: UIOptionActionReadError::none(),
            events,
        })
        .unwrap()
}

fn number_in(bytes: &[u8]) -> Option<f64> {
    let message = UIMessage::parse(bytes).unwrap();
    let batch = message.root::<UIActionBatch>().unwrap();
    let event = message.list(batch.events).unwrap()[0];
    action_number(&UIActionEvent { event, message })
}

#[test]
fn a_fader_action_carries_its_number_and_any_other_value_none() {
    let moved = batch(UIActionPayloadData::Value(UIValue::new(UIValueData::Number(-6.5))));
    assert_eq!(number_in(&moved), Some(-6.5));
    let toggled = batch(UIActionPayloadData::Value(UIValue::boolean(true)));
    assert_eq!(number_in(&toggled), None);
}

/// A bus typed is the strip the page shows, and one the mixer does not
/// declare says so.
#[test]
fn typing_a_bus_the_mixer_lacks_says_so() {
    use acacia_audio_session_editor::catalog::{MIXER_CATEGORY, MIXER_DATA_TYPE};
    use acacia_audio_session_editor::document::{DocumentSession, MIXER_SETTINGS_PATH};

    use super::{BUS, STATUS};
    use crate::editor::{Action, Assets, Editor, act_on, panel};

    let editor = Editor::over(&Assets::default())
        .with_file(
            MIXER_SETTINGS_PATH,
            "type = \"AudioMixerSettingsAsset\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n",
        )
        .with_panel_window();
    editor.inside(|| {
        let mut document =
            DocumentSession::open_settings(MIXER_CATEGORY, MIXER_SETTINGS_PATH, MIXER_DATA_TYPE).unwrap();
        let actions = [Action::typed(BUS, "Nowhere")];
        act_on(
            &mut *panel(MIXER_DATA_TYPE, "acacia-audio.mixer.console"),
            &mut document,
            &actions,
        )
        .unwrap();
    });
    assert_eq!(
        editor.shown(STATUS).as_deref(),
        Some("The mixer declares no bus 'Nowhere'.")
    );
}

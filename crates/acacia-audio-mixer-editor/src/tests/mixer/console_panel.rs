//! What the console page reads off the actions a fader sends.

use acacia_editor_rs::native::PresentationUIEvent;
use acacia_editor_rs::ui::{
    AbiType, UIActionModifiers, UIActionPayload, UIActionPayloadData, UIElementId, UIEvent, UIEventId, UIEventPhase,
    UIEventRecord, UIValue, UIValueData,
};

use super::action_number;

/// One change event carrying `payload`.
fn change_event(payload: UIActionPayloadData) -> UIEvent {
    let record = UIEventRecord::new(
        1,
        1,
        1,
        UIElementId::new(1, 1),
        UIEventId::Change.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(payload),
    )
    .unwrap();
    let mut wire = vec![0u8; <UIEventRecord as AbiType>::ABI_SIZE as usize];
    record.abi_write(&mut wire);
    PresentationUIEvent {
        frame: 1,
        sequence: 1,
        wire,
    }
    .decode(1)
    .unwrap()
}

#[test]
fn a_fader_action_carries_its_number_and_any_other_value_none() {
    let moved = change_event(UIActionPayloadData::Value(UIValue::new(UIValueData::Number(-6.5))));
    assert_eq!(action_number(&moved), Some(-6.5));
    let toggled = change_event(UIActionPayloadData::Value(UIValue::boolean(true)));
    assert_eq!(action_number(&toggled), None);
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

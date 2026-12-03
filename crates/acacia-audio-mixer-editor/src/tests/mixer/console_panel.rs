//! What the console page reads off the actions a fader sends.

use acacia_editor_rs::ui::presentation::UiActionEvent;
use acacia_editor_rs::ui::{
    UiActionBatch, UiActionCursor, UiActionModifiers, UiActionPayload, UiActionPayloadData, UiElementId, UiEventId,
    UiEventPhase, UiMessage, UiMessageRootKind, UiMessageWriter, UiOptionActionReadError, UiValue, UiValueData,
};

use super::action_number;

/// A batch of one change action carrying `payload`.
fn batch(payload: UiActionPayloadData) -> Vec<u8> {
    let mut writer = UiMessageWriter::new(UiMessageRootKind::ActionBatch);
    let event = acacia_editor_rs::ui::UiActionEvent::new(
        1,
        1,
        1,
        UiElementId::new(1, 1),
        UiEventId::Change.at(UiEventPhase::End),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(payload),
    )
    .unwrap();
    let events = writer.push_list(&[event]).unwrap();
    writer
        .finish(&UiActionBatch {
            first_cursor: UiActionCursor::new(0),
            next_cursor: UiActionCursor::new(1),
            error: UiOptionActionReadError::none(),
            events,
        })
        .unwrap()
}

fn number_in(bytes: &[u8]) -> Option<f64> {
    let message = UiMessage::parse(bytes).unwrap();
    let batch = message.root::<UiActionBatch>().unwrap();
    let event = message.list(batch.events).unwrap()[0];
    action_number(&UiActionEvent { event, message })
}

#[test]
fn a_fader_action_carries_its_number_and_any_other_value_none() {
    let moved = batch(UiActionPayloadData::Value(UiValue::new(UiValueData::Number(-6.5))));
    assert_eq!(number_in(&moved), Some(-6.5));
    let toggled = batch(UiActionPayloadData::Value(UiValue::boolean(true)));
    assert_eq!(number_in(&toggled), None);
}

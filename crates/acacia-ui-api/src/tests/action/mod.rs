//! Semantic action envelope and payload rules.

use crate::abi::{AbiError, AbiType, UiUnitScalar};
use crate::arena::{UiSliceRef, UiStringRef};
use crate::ids::{UiActionCursor, UiActionId, UiElementId, UiPointerId, UiPropertyId};
use crate::input::{
    UiActionModifiers, UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerType,
};
use crate::navigation::UiPopupReason;
use crate::option::{UiOptionActionReadError, UiOptionElementId, UiOptionValue};
use crate::value::{UiValue, UiValueData};

use crate::action::{
    UI_EVENT_TABLE, UiActionBatch, UiActionCommand, UiActionCursorOverrun, UiActionDrag,
    UiActionEvent, UiActionKind, UiActionMount, UiActionPayload, UiActionPayloadData,
    UiActionPayloadKind, UiActionPinch, UiActionPopup, UiActionReadError, UiActionReadErrorData,
    UiActionScroll, UiEventId, UiEventKey, UiEventPhase,
};

fn facts(delta_x: f32, delta_y: f32) -> UiPointerFacts {
    UiPointerFacts {
        pointer: UiPointerId::new(1),
        pointer_type: UiPointerType::Mouse,
        button: UiPointerButton::Primary,
        buttons: UiPointerButtons::PRIMARY,
        window_x: 10.0,
        window_y: 20.0,
        delta_x,
        delta_y,
        pressure: UiUnitScalar::ONE,
        click_count: 1,
    }
}

fn event(key: UiEventKey, payload: UiActionPayload) -> Option<UiActionEvent> {
    UiActionEvent::new(
        7,
        9,
        1,
        UiElementId::new(3, 1),
        key,
        UiActionModifiers::SHIFT,
        payload,
    )
}

fn encoded<T: AbiType>(value: &T) -> Vec<u8> {
    let mut bytes = vec![0u8; T::ABI_SIZE as usize];
    value.abi_write(&mut bytes);
    bytes
}

#[test]
fn every_action_kind_is_published_as_a_pair_the_table_carries() {
    for kind in UiActionKind::ALL {
        let (id, phase) = kind.event();
        assert!(
            id.payload_kind(phase).is_some(),
            "{kind:?} is published as {id:?} {phase:?}, which has no row"
        );
    }
    assert_eq!(
        UiActionKind::Mounted.event(),
        (UiEventId::Mount, UiEventPhase::Start)
    );
    assert_eq!(UiActionKind::Tap.event(), UiActionKind::Click.event());
    assert_eq!(
        UiActionKind::Drop.event(),
        (UiEventId::DragOver, UiEventPhase::End)
    );
    assert_eq!(
        UiActionKind::Cancel.event(),
        (UiEventId::Submit, UiEventPhase::Cancel)
    );
}

#[test]
fn the_event_table_names_each_pair_once() {
    for (index, row) in UI_EVENT_TABLE.iter().enumerate() {
        assert!(
            !UI_EVENT_TABLE[..index]
                .iter()
                .any(|earlier| (earlier.id, earlier.phase) == (row.id, row.phase)),
            "{:?} {:?} has two rows",
            row.id,
            row.phase
        );
        assert_eq!(row.id.payload_kind(row.phase), Some(row.payload));
    }
}

#[test]
fn a_pair_with_no_row_carries_nothing() {
    assert_eq!(UiEventId::Click.payload_kind(UiEventPhase::Start), None);
    assert_eq!(
        UiEventId::Click.payload_kind(UiEventPhase::End),
        Some(UiActionPayloadKind::Pointer)
    );
    for phase in UiEventPhase::ALL {
        assert_eq!(UiEventId::Key.payload_kind(*phase), None);
        assert_eq!(UiEventId::Load.payload_kind(*phase), None);
    }
}

#[test]
fn every_payload_kind_is_carried_by_some_row() {
    for payload_kind in UiActionPayloadKind::ALL {
        assert!(
            UI_EVENT_TABLE
                .iter()
                .any(|row| row.payload == *payload_kind),
            "{payload_kind:?} has no row"
        );
    }
}

#[test]
fn an_action_is_still_read_as_the_kind_it_had() {
    let kind = |key, data| {
        event(key, UiActionPayload::new(data))
            .expect("the pair carries the payload")
            .kind
    };
    let text = UiValue::text(UiStringRef {
        offset: 64,
        byte_len: 3,
    });
    let keys = UiValue::new(UiValueData::CollectionKeys(UiSliceRef::EMPTY));
    let change = |property, value| {
        kind(
            UiEventKey::change(property),
            UiActionPayloadData::Value(value),
        )
    };
    assert_eq!(change(UiPropertyId::TEXT, text), UiActionKind::TextChanged);
    assert_eq!(
        change(UiPropertyId::VALUE, UiValue::integer(3)),
        UiActionKind::ValueChanged
    );
    assert_eq!(
        change(UiPropertyId::SELECTED_INDEX, UiValue::integer(2)),
        UiActionKind::SelectionChanged
    );
    assert_eq!(
        change(UiPropertyId::SELECTED_KEYS, keys),
        UiActionKind::SelectionChanged
    );

    let click = UiEventId::Click.at(UiEventPhase::End);
    assert_eq!(
        kind(click, UiActionPayloadData::Pointer(facts(0.0, 0.0))),
        UiActionKind::Click
    );
    let touch = UiPointerFacts {
        pointer_type: UiPointerType::Touch,
        ..facts(0.0, 0.0)
    };
    assert_eq!(
        kind(click, UiActionPayloadData::Pointer(touch)),
        UiActionKind::Tap
    );
}

#[test]
fn every_kind_is_the_one_its_own_pair_is_read_as() {
    for kind in UiActionKind::ALL {
        let (id, phase) = kind.event();
        let key = match kind {
            UiActionKind::TextChanged => UiEventKey::change(UiPropertyId::TEXT),
            UiActionKind::SelectionChanged => UiEventKey::change(UiPropertyId::SELECTED_KEYS),
            UiActionKind::ValueChanged => UiEventKey::change(UiPropertyId::VALUE),
            _ => id.at(phase),
        };
        let pointer = match kind {
            UiActionKind::Tap => UiPointerType::Touch,
            _ => UiPointerType::Mouse,
        };
        let facts = UiPointerFacts {
            pointer_type: pointer,
            ..facts(0.0, 0.0)
        };
        let payload = UiActionPayload::new(UiActionPayloadData::Pointer(facts));
        assert_eq!(UiActionKind::of(key, &payload), Some(*kind));
    }
    let layout = UiEventId::Layout.at(UiEventPhase::End);
    assert_eq!(
        UiActionKind::of(layout, &UiActionPayload::new(UiActionPayloadData::None)),
        None
    );
}

#[test]
fn an_action_round_trips_with_its_declared_payload() {
    let payload = UiActionPayload::new(UiActionPayloadData::Pointer(facts(1.0, 2.0)));
    let action = event(UiEventId::Click.at(UiEventPhase::End), payload)
        .expect("the payload should be accepted");
    let bytes = encoded(&action);
    assert_eq!(UiActionEvent::abi_read(&bytes), Ok(action));
    assert_eq!(action.origin, action.source);
    assert_eq!(
        (action.event, action.phase),
        (UiEventId::Click, UiEventPhase::End)
    );
    assert_eq!(<UiActionEvent as AbiType>::ABI_SIZE, 272);
}

#[test]
fn an_action_carrying_the_wrong_payload_is_refused() {
    let payload = UiActionPayload::new(UiActionPayloadData::Scroll(UiActionScroll {
        delta_x: 1.0,
        delta_y: 0.0,
    }));
    assert!(event(UiEventId::Click.at(UiEventPhase::End), payload).is_none());
}

#[test]
fn a_mismatched_pair_is_rejected_on_decode() {
    let payload = UiActionPayload::new(UiActionPayloadData::Mount(UiActionMount {
        mounted_generation: 2,
    }));
    let mut action = event(UiEventId::Mount.at(UiEventPhase::Start), payload)
        .expect("mount payload is accepted");
    action.kind = UiActionKind::Click;
    (action.event, action.phase) = UiActionKind::Click.event();
    let bytes = encoded(&action);
    assert!(matches!(
        UiActionEvent::abi_read(&bytes),
        Err(AbiError::PayloadKindMismatch { .. })
    ));
}

#[test]
fn a_pair_the_table_does_not_carry_is_rejected_on_decode() {
    let payload = UiActionPayload::new(UiActionPayloadData::Pointer(facts(0.0, 0.0)));
    let mut action =
        event(UiEventId::Click.at(UiEventPhase::End), payload).expect("click payload is accepted");
    action.phase = UiEventPhase::Start;
    assert!(matches!(
        UiActionEvent::abi_read(&encoded(&action)),
        Err(AbiError::OutOfRange { field: "kind", .. })
    ));
}

#[test]
fn a_still_pan_must_report_no_movement() {
    let moving = UiActionPayload::new(UiActionPayloadData::Pointer(facts(3.0, 0.0)));
    let action =
        event(UiEventId::Pan.at(UiEventPhase::Start), moving).expect("the payload kind matches");
    let bytes = encoded(&action);
    assert!(matches!(
        UiActionEvent::abi_read(&bytes),
        Err(AbiError::OutOfRange { .. })
    ));

    let still = UiActionPayload::new(UiActionPayloadData::Pointer(facts(0.0, 0.0)));
    let action =
        event(UiEventId::Pan.at(UiEventPhase::End), still).expect("the payload kind matches");
    assert!(UiActionEvent::abi_read(&encoded(&action)).is_ok());
    let moving = UiActionPayload::new(UiActionPayloadData::Pointer(facts(3.0, 0.0)));
    let action =
        event(UiEventId::Pan.at(UiEventPhase::Update), moving).expect("the payload kind matches");
    assert!(UiActionEvent::abi_read(&encoded(&action)).is_ok());
}

#[test]
fn a_pinch_rejects_a_non_positive_scale() {
    let mut pinch = UiActionPinch::identity(1.0, 2.0);
    pinch.scale = 0.0;
    assert!(matches!(
        UiActionPinch::abi_read(&encoded(&pinch)),
        Err(AbiError::OutOfRange { field: "scale", .. })
    ));
}

#[test]
fn every_payload_variant_round_trips() {
    let payloads = [
        UiActionPayloadData::None,
        UiActionPayloadData::Mount(UiActionMount {
            mounted_generation: 4,
        }),
        UiActionPayloadData::Pointer(facts(0.0, 0.0)),
        UiActionPayloadData::Scroll(UiActionScroll {
            delta_x: -1.0,
            delta_y: 2.0,
        }),
        UiActionPayloadData::Pinch(UiActionPinch::identity(4.0, 5.0)),
        UiActionPayloadData::Focus(UiOptionElementId::some(UiElementId::new(2, 1))),
        UiActionPayloadData::Value(UiValue::integer(3)),
        UiActionPayloadData::Command(UiActionCommand {
            action: UiActionId::from_name("play"),
            argument: UiOptionValue::none(),
        }),
        UiActionPayloadData::Drag(UiActionDrag {
            source: UiElementId::new(1, 1),
            target: UiOptionElementId::none(),
            facts: facts(0.5, 0.5),
            value: UiValue::none(),
        }),
        UiActionPayloadData::Popup(UiActionPopup {
            popup: UiElementId::new(5, 1),
            reason: UiPopupReason::Escape,
        }),
    ];
    assert_eq!(payloads.len(), UiActionPayloadKind::ALL.len());
    for data in payloads {
        let payload = UiActionPayload::new(data);
        assert_eq!(payload.data(), Ok(data));
        assert_eq!(UiActionPayload::abi_read(&encoded(&payload)), Ok(payload));
    }
}

#[test]
fn an_action_id_is_stable_and_reserves_zero_for_no_action() {
    assert_eq!(UiActionId::from_name(""), UiActionId::ZERO);
    assert_ne!(UiActionId::from_name("play"), UiActionId::from_name("load"));
    assert_eq!(UiActionId::from_name("play").get(), 0xc2cb_d863);
    assert!(!UiActionId::from_name("play").is_zero());
}

#[test]
fn a_failed_read_carries_no_events() {
    let error = UiActionReadError::new(UiActionReadErrorData::CursorOverrun(
        UiActionCursorOverrun {
            oldest_available: UiActionCursor::new(40),
            oldest_frame: 9,
        },
    ));
    let batch = UiActionBatch {
        first_cursor: UiActionCursor::new(4),
        next_cursor: UiActionCursor::new(4),
        error: UiOptionActionReadError::some(error),
        events: UiSliceRef::new(64, 1),
    };
    assert!(matches!(
        UiActionBatch::abi_read(&encoded(&batch)),
        Err(AbiError::OutOfRange {
            field: "events",
            ..
        })
    ));

    let served = UiActionBatch {
        events: UiSliceRef::EMPTY,
        ..batch
    };
    assert!(UiActionBatch::abi_read(&encoded(&served)).is_ok());
}

//! Semantic action envelope and payload rules.

use crate::abi::{AbiError, AbiType, UiUnitScalar};
use crate::arena::{UiSliceRef, UiStringRef};
use crate::ids::{UiActionCursor, UiActionId, UiElementId, UiPointerId};
use crate::input::{
    UiActionModifiers, UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerType,
};
use crate::option::{UiOptionActionReadError, UiOptionElementId, UiOptionI64, UiOptionValue};

use crate::action::{
    UiActionBatch, UiActionCommand, UiActionCursorOverrun, UiActionDrag, UiActionEvent,
    UiActionKind, UiActionMount, UiActionPayload, UiActionPayloadData, UiActionPayloadKind,
    UiActionPinch, UiActionPopupClosed, UiActionPopupOpened, UiActionReadError,
    UiActionReadErrorData, UiActionScroll, UiActionSelection,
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
    }
}

fn event(kind: UiActionKind, payload: UiActionPayload) -> Option<UiActionEvent> {
    UiActionEvent::new(
        7,
        9,
        1,
        UiElementId::new(3, 1),
        kind,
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
fn every_action_kind_maps_to_exactly_one_payload() {
    for kind in UiActionKind::ALL {
        let payload_kind = kind.payload_kind();
        assert!(UiActionPayloadKind::ALL.contains(&payload_kind));
    }
    assert_eq!(UiActionKind::ALL.len(), 36);
    assert_eq!(
        UiActionKind::Mounted.payload_kind(),
        UiActionPayloadKind::Mount
    );
    assert_eq!(
        UiActionKind::Tap.payload_kind(),
        UiActionPayloadKind::Pointer
    );
    assert_eq!(UiActionKind::Drop.payload_kind(), UiActionPayloadKind::Drag);
    assert_eq!(
        UiActionKind::Cancel.payload_kind(),
        UiActionPayloadKind::Command
    );
}

#[test]
fn every_payload_kind_is_reachable_from_some_action_kind() {
    for payload_kind in UiActionPayloadKind::ALL {
        assert!(
            UiActionKind::ALL
                .iter()
                .any(|kind| kind.payload_kind() == *payload_kind),
            "{payload_kind:?} has no action kind"
        );
    }
}

#[test]
fn an_action_round_trips_with_its_declared_payload() {
    let payload = UiActionPayload::new(UiActionPayloadData::Pointer(facts(1.0, 2.0)));
    let action = event(UiActionKind::Click, payload).expect("the payload should be accepted");
    let bytes = encoded(&action);
    assert_eq!(UiActionEvent::abi_read(&bytes), Ok(action));
    assert_eq!(<UiActionEvent as AbiType>::ABI_SIZE, 168);
}

#[test]
fn an_action_carrying_the_wrong_payload_is_refused() {
    let payload = UiActionPayload::new(UiActionPayloadData::Scroll(UiActionScroll {
        delta_x: 1.0,
        delta_y: 0.0,
    }));
    assert!(event(UiActionKind::Click, payload).is_none());
}

#[test]
fn a_mismatched_pair_is_rejected_on_decode() {
    let payload = UiActionPayload::new(UiActionPayloadData::Mount(UiActionMount {
        mounted_generation: 2,
    }));
    let mut action = event(UiActionKind::Mounted, payload).expect("mount payload is accepted");
    action.kind = UiActionKind::Click;
    let bytes = encoded(&action);
    assert!(matches!(
        UiActionEvent::abi_read(&bytes),
        Err(AbiError::PayloadKindMismatch { .. })
    ));
}

#[test]
fn a_still_pan_must_report_no_movement() {
    let moving = UiActionPayload::new(UiActionPayloadData::Pan(facts(3.0, 0.0)));
    let action = event(UiActionKind::PanStart, moving).expect("the payload kind matches");
    let bytes = encoded(&action);
    assert!(matches!(
        UiActionEvent::abi_read(&bytes),
        Err(AbiError::OutOfRange { .. })
    ));

    let still = UiActionPayload::new(UiActionPayloadData::Pan(facts(0.0, 0.0)));
    let action = event(UiActionKind::PanEnd, still).expect("the payload kind matches");
    assert!(UiActionEvent::abi_read(&encoded(&action)).is_ok());
    let moving = UiActionPayload::new(UiActionPayloadData::Pan(facts(3.0, 0.0)));
    let action = event(UiActionKind::Pan, moving).expect("the payload kind matches");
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
        UiActionPayloadData::Mount(UiActionMount {
            mounted_generation: 4,
        }),
        UiActionPayloadData::Pointer(facts(0.0, 0.0)),
        UiActionPayloadData::Scroll(UiActionScroll {
            delta_x: -1.0,
            delta_y: 2.0,
        }),
        UiActionPayloadData::Pan(facts(1.0, 1.0)),
        UiActionPayloadData::Pinch(UiActionPinch::identity(4.0, 5.0)),
        UiActionPayloadData::Focus(UiOptionElementId::some(UiElementId::new(2, 1))),
        UiActionPayloadData::Value(crate::value::UiValue::integer(3)),
        UiActionPayloadData::Text(UiStringRef {
            offset: 64,
            byte_len: 3,
        }),
        UiActionPayloadData::Selection(UiActionSelection {
            selected_index: UiOptionI64::some(2),
            selected_keys: UiSliceRef::EMPTY,
        }),
        UiActionPayloadData::Command(UiActionCommand {
            action: UiActionId::from_name("play"),
            argument: UiOptionValue::none(),
        }),
        UiActionPayloadData::Drag(UiActionDrag {
            source: UiElementId::new(1, 1),
            target: UiOptionElementId::none(),
            facts: facts(0.5, 0.5),
            value: crate::value::UiValue::none(),
        }),
        UiActionPayloadData::PopupOpened(UiActionPopupOpened {
            popup: UiElementId::new(5, 1),
            reason: crate::navigation::UiPopupOpenReason::Invoke,
        }),
        UiActionPayloadData::PopupClosed(UiActionPopupClosed {
            popup: UiElementId::new(5, 1),
            reason: crate::navigation::UiPopupCloseReason::Escape,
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

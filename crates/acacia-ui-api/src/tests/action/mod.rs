//! Semantic action envelope and payload rules.

use crate::abi::{AbiDecodeError, AbiType, UiUnitScalar};
use crate::arena::UiSliceRef;
use crate::ids::{UiActionCursor, UiActionId, UiElementId, UiPointerId, UiPropertyId};
use crate::input::{UiActionModifiers, UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerType};
use crate::navigation::UiPopupReason;
use crate::option::{UiOptionActionReadError, UiOptionElementId, UiOptionValue};
use crate::value::UiValue;

use crate::action::{
    UI_EVENT_NAMES, UI_EVENT_TABLE, UiActionBatch, UiActionCommand, UiActionCursorOverrun, UiActionDrag, UiActionEvent,
    UiActionMount, UiActionPayload, UiActionPayloadData, UiActionPayloadKind, UiActionPinch, UiActionPopup,
    UiActionReadError, UiActionReadErrorData, UiActionScroll, UiActionWheel, UiDispatchPhase, UiEventId, UiEventKey,
    UiEventPhase, UiEventSet,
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
    UiActionEvent::new(7, 9, 1, UiElementId::new(3, 1), key, UiActionModifiers::SHIFT, payload)
}

fn encoded<T: AbiType>(value: &T) -> Vec<u8> {
    let mut bytes = vec![0u8; T::ABI_SIZE as usize];
    value.abi_write(&mut bytes);
    bytes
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
fn a_key_event_carries_key_name_text_and_derived_subject() {
    let key = UiEventKey::key("Enter", UiEventPhase::Start);
    assert_eq!(key.id, UiEventId::Key);
    assert_eq!(key.phase, UiEventPhase::Start);
    assert_ne!(key.subject, 0);
    let payload = UiActionPayload::new(UiActionPayloadData::Value(UiValue::text(crate::UiStringRef {
        offset: 0,
        byte_len: 5,
    })));
    let action = event(key, payload).expect("key event payload should be accepted");
    assert_eq!(UiActionEvent::abi_read(&encoded(&action)), Ok(action));
}

#[test]
fn a_pair_with_no_row_carries_nothing() {
    assert_eq!(UiEventId::Click.payload_kind(UiEventPhase::Start), None);
    assert_eq!(
        UiEventId::Click.payload_kind(UiEventPhase::End),
        Some(UiActionPayloadKind::Pointer)
    );
    for phase in [UiEventPhase::Start, UiEventPhase::End, UiEventPhase::Cancel] {
        assert_eq!(UiEventId::Key.payload_kind(phase), Some(UiActionPayloadKind::Value));
    }
    assert_eq!(UiEventId::Key.payload_kind(UiEventPhase::Update), None);
    for phase in UiEventPhase::ALL {
        assert_eq!(UiEventId::Load.payload_kind(*phase), None);
    }
}

#[test]
fn every_payload_kind_is_carried_by_some_row() {
    for payload_kind in UiActionPayloadKind::ALL {
        assert!(
            UI_EVENT_TABLE.iter().any(|row| row.payload == *payload_kind),
            "{payload_kind:?} has no row"
        );
    }
}

#[test]
fn an_action_round_trips_with_its_declared_payload() {
    let payload = UiActionPayload::new(UiActionPayloadData::Pointer(facts(1.0, 2.0)));
    let action = event(UiEventId::Click.at(UiEventPhase::End), payload).expect("the payload should be accepted");
    let bytes = encoded(&action);
    assert_eq!(UiActionEvent::abi_read(&bytes), Ok(action));
    assert_eq!(action.origin, action.source);
    assert_eq!(action.dispatch_phase, UiDispatchPhase::Target);
    assert_eq!((action.event, action.phase), (UiEventId::Click, UiEventPhase::End));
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
    let payload = UiActionPayload::new(UiActionPayloadData::Mount(UiActionMount { mounted_generation: 2 }));
    let mut action = event(UiEventId::Mount.at(UiEventPhase::Start), payload).expect("mount payload is accepted");
    (action.event, action.phase) = (UiEventId::Click, UiEventPhase::End);
    let bytes = encoded(&action);
    assert!(matches!(
        UiActionEvent::abi_read(&bytes),
        Err(AbiDecodeError::PayloadKindMismatch { .. })
    ));
}

#[test]
fn a_pair_the_table_does_not_carry_is_rejected_on_decode() {
    let payload = UiActionPayload::new(UiActionPayloadData::Pointer(facts(0.0, 0.0)));
    let mut action = event(UiEventId::Click.at(UiEventPhase::End), payload).expect("click payload is accepted");
    action.phase = UiEventPhase::Start;
    assert!(matches!(
        UiActionEvent::abi_read(&encoded(&action)),
        Err(AbiDecodeError::PayloadKindMismatch { .. })
    ));
}

#[test]
fn a_row_of_the_table_is_all_an_event_needs_to_be_published() {
    let nothing = UiActionPayload::new(UiActionPayloadData::None);
    let layout = event(UiEventId::Layout.at(UiEventPhase::End), nothing).expect("the table carries the pair");
    assert_eq!(layout.what(), (UiEventId::Layout, UiEventPhase::End));
    assert_eq!(UiActionEvent::abi_read(&encoded(&layout)), Ok(layout));
    assert!(event(UiEventId::Load.at(UiEventPhase::End), nothing).is_none());
}

#[test]
fn a_still_pan_must_report_no_movement() {
    let moving = UiActionPayload::new(UiActionPayloadData::Pointer(facts(3.0, 0.0)));
    let action = event(UiEventId::Pan.at(UiEventPhase::Start), moving).expect("the payload kind matches");
    let bytes = encoded(&action);
    assert!(matches!(
        UiActionEvent::abi_read(&bytes),
        Err(AbiDecodeError::OutOfRange { .. })
    ));

    let still = UiActionPayload::new(UiActionPayloadData::Pointer(facts(0.0, 0.0)));
    let action = event(UiEventId::Pan.at(UiEventPhase::End), still).expect("the payload kind matches");
    assert!(UiActionEvent::abi_read(&encoded(&action)).is_ok());
    let moving = UiActionPayload::new(UiActionPayloadData::Pointer(facts(3.0, 0.0)));
    let action = event(UiEventId::Pan.at(UiEventPhase::Update), moving).expect("the payload kind matches");
    assert!(UiActionEvent::abi_read(&encoded(&action)).is_ok());
}

#[test]
fn a_pinch_rejects_a_non_positive_scale() {
    let mut pinch = UiActionPinch::identity(1.0, 2.0);
    pinch.scale = 0.0;
    assert!(matches!(
        UiActionPinch::abi_read(&encoded(&pinch)),
        Err(AbiDecodeError::OutOfRange { field: "scale", .. })
    ));
}

#[test]
fn every_payload_variant_round_trips() {
    let payloads = [
        UiActionPayloadData::None,
        UiActionPayloadData::Mount(UiActionMount { mounted_generation: 4 }),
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
        UiActionPayloadData::Wheel(UiActionWheel {
            facts: facts(0.0, 0.0),
            delta_x: 2.0,
            delta_y: -3.0,
            delta_mode: crate::UiWheelDeltaMode::Line,
            reserved: crate::UiReserved32::ZERO,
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
fn wheel_rejects_invalid_units_deltas_and_reserved_bytes() {
    let wheel = UiActionWheel {
        facts: facts(0.0, 0.0),
        delta_x: 1.0,
        delta_y: -2.0,
        delta_mode: crate::UiWheelDeltaMode::Line,
        reserved: crate::UiReserved32::ZERO,
    };
    assert_eq!(<UiActionWheel as AbiType>::ABI_SIZE, 64);
    for (offset, value) in [(48, f32::INFINITY.to_bits()), (56, 3), (60, 1)] {
        let mut bytes = encoded(&wheel);
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert!(UiActionWheel::abi_read(&bytes).is_err());
    }

    let payload = UiActionPayload::new(UiActionPayloadData::Wheel(wheel));
    let mut action = event(UiEventId::Wheel.at(UiEventPhase::End), payload).unwrap();
    for phase in UiDispatchPhase::ALL {
        action.dispatch_phase = *phase;
        assert_eq!(UiActionEvent::abi_read(&encoded(&action)), Ok(action));
    }
    let mut bytes = encoded(&action);
    bytes[264] = 3;
    assert!(UiActionEvent::abi_read(&bytes).is_err());
}

#[test]
fn dom_event_flags_follow_the_web_event_types() {
    let non_bubbling = [
        "mount",
        "pointerenter",
        "pointerleave",
        "scroll",
        "scrollend",
        "focus",
        "blur",
        "cancel",
        "toggle",
        "layout",
    ];
    let non_composed = [
        "mount",
        "pointerenter",
        "pointerleave",
        "scroll",
        "scrollend",
        "change",
        "submit",
        "reset",
        "cancel",
        "toggle",
        "layout",
    ];
    for named in UI_EVENT_NAMES {
        let row = UI_EVENT_TABLE
            .iter()
            .find(|row| (row.id, row.phase) == (named.id, named.phase))
            .unwrap();
        // A dialog's `cancel` stays at the dialog; a file input's bubbles
        // (HTML §4.10.5.1.18).
        let file_cancel = (named.id, named.phase) == (UiEventId::Input, UiEventPhase::Cancel);
        assert_eq!(
            row.bubbles,
            file_cancel || !non_bubbling.contains(&named.name),
            "{}",
            named.name
        );
        assert_eq!(row.composed, !non_composed.contains(&named.name), "{}", named.name);
        assert_eq!(named.id.bubbles(named.phase), row.bubbles);
        assert_eq!(named.id.composed(named.phase), row.composed);
    }
    assert!(!UiEventId::Load.bubbles(UiEventPhase::End));
    assert!(!UiEventId::Load.composed(UiEventPhase::End));
}

/// The events whose default a listener may cancel are the web's `click`,
/// `submit`, `reset`, `command`, `keydown` and `keyup`; a key's cancel
/// record, a dialog's `cancel` and every other pair are not.
#[test]
fn a_listener_can_cancel_a_click_a_submit_a_reset_a_command_and_a_key() {
    use UiEventPhase::{End, Start};
    let cancelable = [
        (UiEventId::Click, End),
        (UiEventId::Submit, End),
        (UiEventId::Reset, End),
        (UiEventId::Command, End),
        (UiEventId::Key, Start),
        (UiEventId::Key, End),
    ];
    for row in UI_EVENT_TABLE {
        let expected = cancelable.contains(&(row.id, row.phase));
        assert_eq!(row.cancelable, expected, "{:?} {:?}", row.id, row.phase);
        assert_eq!(row.id.cancelable(row.phase), expected);
    }
    assert!(!UiEventId::Key.cancelable(UiEventPhase::Cancel));
    assert!(!UiEventId::Submit.cancelable(UiEventPhase::Cancel));
    assert!(!UiEventId::Click.cancelable(Start), "a pair the UI never publishes");
}

#[test]
fn an_action_id_is_stable_and_reserves_zero_for_no_action() {
    assert_eq!(UiActionId::from_name(""), UiActionId::ZERO);
    assert_ne!(UiActionId::from_name("play"), UiActionId::from_name("load"));
    assert_eq!(UiActionId::from_name("play").value(), 0xc2cb_d863);
    assert!(!UiActionId::from_name("play").is_zero());
}

#[test]
fn a_movement_names_the_property_or_the_keyframes_it_moves_by() {
    let opacity = UiPropertyId::new(7);
    assert_eq!(
        UiEventKey::transition(opacity, UiEventPhase::Cancel),
        UiEventKey {
            id: UiEventId::Transition,
            phase: UiEventPhase::Cancel,
            subject: 7,
        }
    );
    assert_eq!(
        UiEventKey::animation("fade", UiEventPhase::Start),
        UiEventKey {
            id: UiEventId::Animation,
            phase: UiEventPhase::Start,
            subject: UiActionId::from_name("fade").value(),
        },
        "a keyframes name derives the number every authored name derives"
    );
}

#[test]
fn only_a_change_names_the_property_it_changed() {
    let checked = UiPropertyId::new(1004);
    let value = UiActionPayload::new(UiActionPayloadData::Value(UiValue::boolean(true)));
    let change = event(UiEventKey::change(checked), value).expect("a change carries a value");
    assert_eq!(change.changed(), Some(checked));
    assert_eq!(change.edited(), Some(checked));
    let input = event(UiEventKey::input(checked), value).expect("an input carries a value");
    assert_eq!(input.changed(), None);
    assert_eq!(input.edited(), Some(checked));

    let pointer = UiActionPayload::new(UiActionPayloadData::Pointer(facts(0.0, 0.0)));
    let click = event(UiEventId::Click.at(UiEventPhase::End), pointer).expect("a click carries a pointer");
    assert_eq!(click.changed(), None);
}

#[test]
fn a_failed_read_carries_no_events() {
    let error = UiActionReadError::new(UiActionReadErrorData::CursorOverrun(UiActionCursorOverrun {
        oldest_available: UiActionCursor::new(40),
        oldest_frame: 9,
    }));
    let batch = UiActionBatch {
        first_cursor: UiActionCursor::new(4),
        next_cursor: UiActionCursor::new(4),
        error: UiOptionActionReadError::some(error),
        events: UiSliceRef::new(64, 1),
    };
    assert!(matches!(
        UiActionBatch::abi_read(&encoded(&batch)),
        Err(AbiDecodeError::OutOfRange { field: "events", .. })
    ));

    let served = UiActionBatch {
        events: UiSliceRef::EMPTY,
        ..batch
    };
    assert!(UiActionBatch::abi_read(&encoded(&served)).is_ok());
}

#[test]
fn every_published_event_pair_has_a_web_name_in_the_explicit_table() {
    for row in UI_EVENT_TABLE {
        assert!(
            UI_EVENT_NAMES
                .iter()
                .any(|named| (named.id, named.phase) == (row.id, row.phase)),
            "missing web name for ({:?}, {:?})",
            row.id,
            row.phase
        );
    }
    for (index, named) in UI_EVENT_NAMES.iter().enumerate() {
        assert!(
            !named.name.is_empty() && named.name.bytes().all(|b| b.is_ascii_lowercase()),
            "web event name `{}` must be lowercase ASCII",
            named.name
        );
        assert!(
            UI_EVENT_TABLE
                .iter()
                .any(|row| (row.id, row.phase) == (named.id, named.phase)),
            "name `{}` targets unpublished ({:?}, {:?})",
            named.name,
            named.id,
            named.phase
        );
        assert!(
            !UI_EVENT_NAMES[..index]
                .iter()
                .any(|earlier| (earlier.id, earlier.phase) == (named.id, named.phase)),
            "duplicate web name entry for ({:?}, {:?})",
            named.id,
            named.phase
        );
    }
}

#[test]
fn event_set_addresses_each_id_and_phase_at_bit_id_times_four_plus_phase() {
    assert!(UiEventSet::EMPTY.is_empty());
    assert_eq!(UiEventSet::EMPTY.bits(), 0);
    assert_eq!(UiEventSet::from_bits(0), UiEventSet::EMPTY);

    let bit = |id: u32, phase: u32| 1u128 << (id * 4 + phase);

    let enter = UiEventSet::of(UiEventId::Hover, UiEventPhase::Start);
    assert!(!enter.is_empty());
    assert_eq!(enter.bits(), bit(1, 0));
    assert!(enter.contains(UiEventId::Hover, UiEventPhase::Start));
    assert!(!enter.contains(UiEventId::Hover, UiEventPhase::Update));
    assert!(!enter.contains(UiEventId::Hover, UiEventPhase::End));
    assert!(!enter.contains(UiEventId::Mount, UiEventPhase::Start));

    let leave = UiEventSet::of(UiEventId::Hover, UiEventPhase::End);
    assert_eq!(leave.bits(), bit(1, 2));

    let mut both = enter | leave;
    assert!(both.contains(UiEventId::Hover, UiEventPhase::Start));
    assert!(!both.contains(UiEventId::Hover, UiEventPhase::Update));
    assert!(both.contains(UiEventId::Hover, UiEventPhase::End));
    assert!(both.intersects(enter));
    assert!(!both.intersects(UiEventSet::of(UiEventId::Hover, UiEventPhase::Update)));

    let keyup =
        UiEventSet::of(UiEventId::Key, UiEventPhase::End) | UiEventSet::of(UiEventId::Key, UiEventPhase::Cancel);
    assert_eq!(keyup.bits(), bit(14, 2) | bit(14, 3));
    both |= keyup;
    assert!(both.contains(UiEventId::Key, UiEventPhase::End));
    assert!(both.contains(UiEventId::Key, UiEventPhase::Cancel));
    assert!(!both.contains(UiEventId::Key, UiEventPhase::Start));
    assert_eq!(UiEventSet::from_bits(both.bits()), both);
}

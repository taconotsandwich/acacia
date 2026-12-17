//! Semantic action envelope and payload rules.

use crate::abi::{AbiDecodeError, AbiType, UIUnitScalar};
use crate::arena::UISliceRef;
use crate::ids::{UIActionCursor, UIActionId, UIElementId, UIPointerId, UIPropertyId};
use crate::input::{UIActionModifiers, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerType};
use crate::navigation::UIPopupReason;
use crate::option::{UIOptionActionReadError, UIOptionElementId, UIOptionValue};
use crate::value::UIValue;

use crate::action::{
    UI_EVENT_NAMES, UI_EVENT_TABLE, UIActionBatch, UIActionCommand, UIActionCursorOverrun, UIActionDrag, UIActionEvent,
    UIActionMount, UIActionPayload, UIActionPayloadData, UIActionPayloadKind, UIActionPinch, UIActionPopup,
    UIActionReadError, UIActionReadErrorData, UIActionScroll, UIActionWheel, UIDispatchPhase, UIEventId, UIEventKey,
    UIEventPhase, UIEventSet,
};

fn facts(delta_x: f32, delta_y: f32) -> UIPointerFacts {
    UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::PRIMARY,
        window_x: 10.0,
        window_y: 20.0,
        delta_x,
        delta_y,
        pressure: UIUnitScalar::ONE,
        click_count: 1,
    }
}

fn event(key: UIEventKey, payload: UIActionPayload) -> Option<UIActionEvent> {
    UIActionEvent::new(7, 9, 1, UIElementId::new(3, 1), key, UIActionModifiers::SHIFT, payload)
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
    let key = UIEventKey::key("Enter", UIEventPhase::Start);
    assert_eq!(key.id, UIEventId::Key);
    assert_eq!(key.phase, UIEventPhase::Start);
    assert_ne!(key.subject, 0);
    let payload = UIActionPayload::new(UIActionPayloadData::Value(UIValue::text(crate::UIStringRef {
        offset: 0,
        byte_len: 5,
    })));
    let action = event(key, payload).expect("key event payload should be accepted");
    assert_eq!(UIActionEvent::abi_read(&encoded(&action)), Ok(action));
}

#[test]
fn a_pair_with_no_row_carries_nothing() {
    assert_eq!(UIEventId::Click.payload_kind(UIEventPhase::Start), None);
    assert_eq!(
        UIEventId::Click.payload_kind(UIEventPhase::End),
        Some(UIActionPayloadKind::Pointer)
    );
    for phase in [UIEventPhase::Start, UIEventPhase::End, UIEventPhase::Cancel] {
        assert_eq!(UIEventId::Key.payload_kind(phase), Some(UIActionPayloadKind::Value));
    }
    assert_eq!(UIEventId::Key.payload_kind(UIEventPhase::Update), None);
    for phase in UIEventPhase::ALL {
        assert_eq!(UIEventId::Load.payload_kind(*phase), None);
    }
}

#[test]
fn every_payload_kind_is_carried_by_some_row() {
    for payload_kind in UIActionPayloadKind::ALL {
        assert!(
            UI_EVENT_TABLE.iter().any(|row| row.payload == *payload_kind),
            "{payload_kind:?} has no row"
        );
    }
}

#[test]
fn an_action_round_trips_with_its_declared_payload() {
    let payload = UIActionPayload::new(UIActionPayloadData::Pointer(facts(1.0, 2.0)));
    let action = event(UIEventId::Click.at(UIEventPhase::End), payload).expect("the payload should be accepted");
    let bytes = encoded(&action);
    assert_eq!(UIActionEvent::abi_read(&bytes), Ok(action));
    assert_eq!(action.origin, action.source);
    assert_eq!(action.dispatch_phase, UIDispatchPhase::Target);
    assert_eq!((action.event, action.phase), (UIEventId::Click, UIEventPhase::End));
    assert_eq!(<UIActionEvent as AbiType>::ABI_SIZE, 272);
}

#[test]
fn an_action_carrying_the_wrong_payload_is_refused() {
    let payload = UIActionPayload::new(UIActionPayloadData::Scroll(UIActionScroll {
        delta_x: 1.0,
        delta_y: 0.0,
    }));
    assert!(event(UIEventId::Click.at(UIEventPhase::End), payload).is_none());
}

#[test]
fn a_mismatched_pair_is_rejected_on_decode() {
    let payload = UIActionPayload::new(UIActionPayloadData::Mount(UIActionMount { mounted_generation: 2 }));
    let mut action = event(UIEventId::Mount.at(UIEventPhase::Start), payload).expect("mount payload is accepted");
    (action.event, action.phase) = (UIEventId::Click, UIEventPhase::End);
    let bytes = encoded(&action);
    assert!(matches!(
        UIActionEvent::abi_read(&bytes),
        Err(AbiDecodeError::PayloadKindMismatch { .. })
    ));
}

#[test]
fn a_pair_the_table_does_not_carry_is_rejected_on_decode() {
    let payload = UIActionPayload::new(UIActionPayloadData::Pointer(facts(0.0, 0.0)));
    let mut action = event(UIEventId::Click.at(UIEventPhase::End), payload).expect("click payload is accepted");
    action.phase = UIEventPhase::Start;
    assert!(matches!(
        UIActionEvent::abi_read(&encoded(&action)),
        Err(AbiDecodeError::PayloadKindMismatch { .. })
    ));
}

#[test]
fn a_row_of_the_table_is_all_an_event_needs_to_be_published() {
    let nothing = UIActionPayload::new(UIActionPayloadData::None);
    let layout = event(UIEventId::Layout.at(UIEventPhase::End), nothing).expect("the table carries the pair");
    assert_eq!(layout.what(), (UIEventId::Layout, UIEventPhase::End));
    assert_eq!(UIActionEvent::abi_read(&encoded(&layout)), Ok(layout));
    assert!(event(UIEventId::Load.at(UIEventPhase::End), nothing).is_none());
}

#[test]
fn a_still_pan_must_report_no_movement() {
    let moving = UIActionPayload::new(UIActionPayloadData::Pointer(facts(3.0, 0.0)));
    let action = event(UIEventId::Pan.at(UIEventPhase::Start), moving).expect("the payload kind matches");
    let bytes = encoded(&action);
    assert!(matches!(
        UIActionEvent::abi_read(&bytes),
        Err(AbiDecodeError::OutOfRange { .. })
    ));

    let still = UIActionPayload::new(UIActionPayloadData::Pointer(facts(0.0, 0.0)));
    let action = event(UIEventId::Pan.at(UIEventPhase::End), still).expect("the payload kind matches");
    assert!(UIActionEvent::abi_read(&encoded(&action)).is_ok());
    let moving = UIActionPayload::new(UIActionPayloadData::Pointer(facts(3.0, 0.0)));
    let action = event(UIEventId::Pan.at(UIEventPhase::Update), moving).expect("the payload kind matches");
    assert!(UIActionEvent::abi_read(&encoded(&action)).is_ok());
}

#[test]
fn a_pinch_rejects_a_non_positive_scale() {
    let mut pinch = UIActionPinch::identity(1.0, 2.0);
    pinch.scale = 0.0;
    assert!(matches!(
        UIActionPinch::abi_read(&encoded(&pinch)),
        Err(AbiDecodeError::OutOfRange { field: "scale", .. })
    ));
}

#[test]
fn every_payload_variant_round_trips() {
    let payloads = [
        UIActionPayloadData::None,
        UIActionPayloadData::Mount(UIActionMount { mounted_generation: 4 }),
        UIActionPayloadData::Pointer(facts(0.0, 0.0)),
        UIActionPayloadData::Scroll(UIActionScroll {
            delta_x: -1.0,
            delta_y: 2.0,
        }),
        UIActionPayloadData::Pinch(UIActionPinch::identity(4.0, 5.0)),
        UIActionPayloadData::Focus(UIOptionElementId::some(UIElementId::new(2, 1))),
        UIActionPayloadData::Value(UIValue::integer(3)),
        UIActionPayloadData::Command(UIActionCommand {
            action: UIActionId::from_name("play"),
            argument: UIOptionValue::none(),
        }),
        UIActionPayloadData::Drag(UIActionDrag {
            source: UIElementId::new(1, 1),
            target: UIOptionElementId::none(),
            facts: facts(0.5, 0.5),
            value: UIValue::none(),
        }),
        UIActionPayloadData::Wheel(UIActionWheel {
            facts: facts(0.0, 0.0),
            delta_x: 2.0,
            delta_y: -3.0,
            delta_mode: crate::UIWheelDeltaMode::Line,
            reserved: crate::UIReserved32::ZERO,
        }),
        UIActionPayloadData::Popup(UIActionPopup {
            popup: UIElementId::new(5, 1),
            reason: UIPopupReason::Escape,
        }),
    ];
    assert_eq!(payloads.len(), UIActionPayloadKind::ALL.len());
    for data in payloads {
        let payload = UIActionPayload::new(data);
        assert_eq!(payload.data(), Ok(data));
        assert_eq!(UIActionPayload::abi_read(&encoded(&payload)), Ok(payload));
    }
}

#[test]
fn wheel_rejects_invalid_units_deltas_and_reserved_bytes() {
    let wheel = UIActionWheel {
        facts: facts(0.0, 0.0),
        delta_x: 1.0,
        delta_y: -2.0,
        delta_mode: crate::UIWheelDeltaMode::Line,
        reserved: crate::UIReserved32::ZERO,
    };
    assert_eq!(<UIActionWheel as AbiType>::ABI_SIZE, 64);
    for (offset, value) in [(48, f32::INFINITY.to_bits()), (56, 3), (60, 1)] {
        let mut bytes = encoded(&wheel);
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert!(UIActionWheel::abi_read(&bytes).is_err());
    }

    let payload = UIActionPayload::new(UIActionPayloadData::Wheel(wheel));
    let mut action = event(UIEventId::Wheel.at(UIEventPhase::End), payload).unwrap();
    for phase in UIDispatchPhase::ALL {
        action.dispatch_phase = *phase;
        assert_eq!(UIActionEvent::abi_read(&encoded(&action)), Ok(action));
    }
    let mut bytes = encoded(&action);
    bytes[264] = 3;
    assert!(UIActionEvent::abi_read(&bytes).is_err());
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
        let file_cancel = (named.id, named.phase) == (UIEventId::Input, UIEventPhase::Cancel);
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
    assert!(!UIEventId::Load.bubbles(UIEventPhase::End));
    assert!(!UIEventId::Load.composed(UIEventPhase::End));
}

/// The events whose default a listener may cancel are the web's `click`,
/// `submit`, `reset`, `command`, `keydown` and `keyup`; a key's cancel
/// record, a dialog's `cancel` and every other pair are not.
#[test]
fn a_listener_can_cancel_a_click_a_submit_a_reset_a_command_and_a_key() {
    use UIEventPhase::{End, Start};
    let cancelable = [
        (UIEventId::Click, End),
        (UIEventId::Submit, End),
        (UIEventId::Reset, End),
        (UIEventId::Command, End),
        (UIEventId::Key, Start),
        (UIEventId::Key, End),
    ];
    for row in UI_EVENT_TABLE {
        let expected = cancelable.contains(&(row.id, row.phase));
        assert_eq!(row.cancelable, expected, "{:?} {:?}", row.id, row.phase);
        assert_eq!(row.id.cancelable(row.phase), expected);
    }
    assert!(!UIEventId::Key.cancelable(UIEventPhase::Cancel));
    assert!(!UIEventId::Submit.cancelable(UIEventPhase::Cancel));
    assert!(!UIEventId::Click.cancelable(Start), "a pair the UI never publishes");
}

#[test]
fn an_action_id_is_stable_and_reserves_zero_for_no_action() {
    assert_eq!(UIActionId::from_name(""), UIActionId::NONE);
    assert_ne!(UIActionId::from_name("play"), UIActionId::from_name("load"));
    assert_eq!(UIActionId::from_name("play").value(), 0xc2cb_d863);
    assert!(!UIActionId::from_name("play").is_none());
}

#[test]
fn a_movement_names_the_property_or_the_keyframes_it_moves_by() {
    let opacity = UIPropertyId::new(7);
    assert_eq!(
        UIEventKey::transition(opacity, UIEventPhase::Cancel),
        UIEventKey {
            id: UIEventId::Transition,
            phase: UIEventPhase::Cancel,
            subject: 7,
        }
    );
    assert_eq!(
        UIEventKey::animation("fade", UIEventPhase::Start),
        UIEventKey {
            id: UIEventId::Animation,
            phase: UIEventPhase::Start,
            subject: UIActionId::from_name("fade").value(),
        },
        "a keyframes name derives the number every authored name derives"
    );
}

#[test]
fn only_a_change_names_the_property_it_changed() {
    let checked = UIPropertyId::new(1004);
    let value = UIActionPayload::new(UIActionPayloadData::Value(UIValue::boolean(true)));
    let change = event(UIEventKey::change(checked), value).expect("a change carries a value");
    assert_eq!(change.changed(), Some(checked));
    assert_eq!(change.edited(), Some(checked));
    let input = event(UIEventKey::input(checked), value).expect("an input carries a value");
    assert_eq!(input.changed(), None);
    assert_eq!(input.edited(), Some(checked));

    let pointer = UIActionPayload::new(UIActionPayloadData::Pointer(facts(0.0, 0.0)));
    let click = event(UIEventId::Click.at(UIEventPhase::End), pointer).expect("a click carries a pointer");
    assert_eq!(click.changed(), None);
}

#[test]
fn a_failed_read_carries_no_events() {
    let error = UIActionReadError::new(UIActionReadErrorData::CursorOverrun(UIActionCursorOverrun {
        oldest_available: UIActionCursor::new(40),
        oldest_frame: 9,
    }));
    let batch = UIActionBatch {
        first_cursor: UIActionCursor::new(4),
        next_cursor: UIActionCursor::new(4),
        error: UIOptionActionReadError::some(error),
        events: UISliceRef::new(64, 1),
    };
    assert!(matches!(
        UIActionBatch::abi_read(&encoded(&batch)),
        Err(AbiDecodeError::OutOfRange { field: "events", .. })
    ));

    let served = UIActionBatch {
        events: UISliceRef::EMPTY,
        ..batch
    };
    assert!(UIActionBatch::abi_read(&encoded(&served)).is_ok());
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
    assert!(UIEventSet::EMPTY.is_empty());
    assert_eq!(UIEventSet::EMPTY.bits(), 0);
    assert_eq!(UIEventSet::from_bits(0), UIEventSet::EMPTY);

    let bit = |id: u32, phase: u32| 1u128 << (id * 4 + phase);

    let enter = UIEventSet::of(UIEventId::Hover, UIEventPhase::Start);
    assert!(!enter.is_empty());
    assert_eq!(enter.bits(), bit(1, 0));
    assert!(enter.contains(UIEventId::Hover, UIEventPhase::Start));
    assert!(!enter.contains(UIEventId::Hover, UIEventPhase::Update));
    assert!(!enter.contains(UIEventId::Hover, UIEventPhase::End));
    assert!(!enter.contains(UIEventId::Mount, UIEventPhase::Start));

    let leave = UIEventSet::of(UIEventId::Hover, UIEventPhase::End);
    assert_eq!(leave.bits(), bit(1, 2));

    let mut both = enter | leave;
    assert!(both.contains(UIEventId::Hover, UIEventPhase::Start));
    assert!(!both.contains(UIEventId::Hover, UIEventPhase::Update));
    assert!(both.contains(UIEventId::Hover, UIEventPhase::End));
    assert!(both.intersects(enter));
    assert!(!both.intersects(UIEventSet::of(UIEventId::Hover, UIEventPhase::Update)));

    let keyup =
        UIEventSet::of(UIEventId::Key, UIEventPhase::End) | UIEventSet::of(UIEventId::Key, UIEventPhase::Cancel);
    assert_eq!(keyup.bits(), bit(14, 2) | bit(14, 3));
    both |= keyup;
    assert!(both.contains(UIEventId::Key, UIEventPhase::End));
    assert!(both.contains(UIEventId::Key, UIEventPhase::Cancel));
    assert!(!both.contains(UIEventId::Key, UIEventPhase::Start));
    assert_eq!(UIEventSet::from_bits(both.bits()), both);
}

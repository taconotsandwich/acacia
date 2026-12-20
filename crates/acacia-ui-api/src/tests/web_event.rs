use acacia_core::Entity;
use acacia_events::PropagationOutcome;

use crate::abi::{AbiType, UIUnitScalar};
use crate::action::{
    UIActionCommand, UIActionDrag, UIActionPayload, UIActionPayloadData, UIActionPopup, UIActionScroll, UIActionWheel,
    UIDispatchPhase, UIEventId, UIEventKey, UIEventPhase, UIEventRecord,
};
use crate::arena::UIStringRef;
use crate::ids::{UIActionId, UIElementId, UIPointerId, UIPropertyId};
use crate::input::{
    UIActionModifiers, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerType, UIWheelDeltaMode,
};
use crate::navigation::UIPopupReason;
use crate::option::{UIOptionElementId, UIOptionValue};
use crate::presentation::UIValue as OwnedValue;
use crate::value::UIValue;
use crate::web_event::UIEvent;

fn facts() -> UIPointerFacts {
    UIPointerFacts {
        pointer: UIPointerId::new(4),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::PRIMARY,
        window_x: 12.0,
        window_y: 34.0,
        delta_x: 1.5,
        delta_y: -2.5,
        pressure: UIUnitScalar::ONE,
        click_count: 2,
    }
}

fn wire_bytes(record: &UIEventRecord, arena: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; <UIEventRecord as AbiType>::ABI_SIZE as usize];
    record.abi_write(&mut out);
    out.extend_from_slice(arena);
    out
}

#[test]
fn pointer_keyboard_focus_input_wheel_drag_toggle_command_and_scroll_decode_into_web_events() {
    let canvas = Entity::new(1, 1);
    let target = UIElementId::new(9, 1);

    let mut click = UIEventRecord::new(
        1,
        2,
        3,
        target,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::SHIFT,
        UIActionPayload::new(UIActionPayloadData::Pointer(facts())),
    )
    .unwrap();
    click.authored_id = UIStringRef { offset: 0, byte_len: 3 };
    let decoded = UIEvent::from_wire_bytes(canvas, &wire_bytes(&click, b"btn"), 10, 20).unwrap();
    assert_eq!(decoded.event_type(), "click");
    assert_eq!(decoded.authored_id(), "btn");
    assert_eq!(decoded.frame(), 10);
    assert_eq!(decoded.sequence(), 20);
    assert!(decoded.bubbles());
    assert!(decoded.cancelable());
    let ptr = decoded.as_pointer().unwrap();
    assert_eq!(ptr.client_x, 12.0);
    assert_eq!(ptr.click_count, 2);

    let key = UIEventRecord::new(
        1,
        2,
        3,
        target,
        UIEventKey::key("Enter", UIEventPhase::Start),
        UIActionModifiers::CONTROL,
        UIActionPayload::new(UIActionPayloadData::Value(UIValue::text(UIStringRef {
            offset: 0,
            byte_len: 5,
        }))),
    )
    .unwrap();
    let decoded = UIEvent::from_wire(canvas, &key, b"Enter").unwrap();
    assert_eq!(decoded.event_type(), "keydown");
    let kb = decoded.as_keyboard().unwrap();
    assert_eq!(kb.key, "Enter");
    assert!(kb.ctrl_key);
    assert!(!kb.shift_key);

    let focus = UIEventRecord::new(
        1,
        2,
        3,
        target,
        UIEventId::Focus.at(UIEventPhase::Start),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Focus(UIOptionElementId::some(UIElementId::new(
            2, 1,
        )))),
    )
    .unwrap();
    let decoded = UIEvent::from_wire(canvas, &focus, &[]).unwrap();
    assert_eq!(decoded.event_type(), "focus");
    assert!(!decoded.bubbles());
    assert_eq!(decoded.as_focus().unwrap().related_target, Some(UIElementId::new(2, 1)));

    let change = UIEventRecord::new(
        1,
        2,
        3,
        target,
        UIEventKey::change(UIPropertyId::TEXT),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Value(UIValue::text(UIStringRef {
            offset: 0,
            byte_len: 2,
        }))),
    )
    .unwrap();
    let decoded = UIEvent::from_wire(canvas, &change, b"hi").unwrap();
    assert_eq!(decoded.event_type(), "change");
    assert_eq!(decoded.changed(), Some(UIPropertyId::TEXT));
    assert_eq!(decoded.as_input().unwrap().value, OwnedValue::Text("hi".into()));

    let wheel = UIEventRecord::new(
        1,
        2,
        3,
        target,
        UIEventId::Wheel.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Wheel(UIActionWheel {
            facts: facts(),
            delta_x: 3.0,
            delta_y: -4.0,
            delta_mode: UIWheelDeltaMode::Line,
            reserved: crate::UIReserved32::ZERO,
        })),
    )
    .unwrap();
    let decoded = UIEvent::from_wire(canvas, &wheel, &[]).unwrap();
    assert_eq!(decoded.event_type(), "wheel");
    assert_eq!(decoded.as_wheel().unwrap().delta_y, -4.0);

    let drag = UIEventRecord::new(
        1,
        2,
        3,
        target,
        UIEventId::Drag.at(UIEventPhase::Start),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Drag(UIActionDrag {
            source: target,
            target: UIOptionElementId::none(),
            facts: facts(),
            value: UIValue::integer(7),
        })),
    )
    .unwrap();
    let decoded = UIEvent::from_wire(canvas, &drag, &[]).unwrap();
    assert_eq!(decoded.event_type(), "dragstart");
    assert_eq!(decoded.as_drag().unwrap().value, OwnedValue::Integer(7));

    let toggle = UIEventRecord::new(
        1,
        2,
        3,
        target,
        UIEventId::Popup.at(UIEventPhase::Start),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Popup(UIActionPopup {
            popup: target,
            reason: UIPopupReason::Escape,
        })),
    )
    .unwrap();
    let decoded = UIEvent::from_wire(canvas, &toggle, &[]).unwrap();
    assert_eq!(decoded.event_type(), "toggle");
    assert!(decoded.as_toggle().unwrap().is_open);

    let cmd = UIEventRecord::new(
        1,
        2,
        3,
        target,
        UIEventId::Command.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Command(UIActionCommand {
            action: UIActionId::from_name("--go"),
            argument: UIOptionValue::none(),
        })),
    )
    .unwrap();
    let decoded = UIEvent::from_wire(canvas, &cmd, &[]).unwrap();
    assert_eq!(decoded.event_type(), "command");
    assert_eq!(decoded.as_command().unwrap().command, UIActionId::from_name("--go"));

    let scroll = UIEventRecord::new(
        1,
        2,
        3,
        target,
        UIEventId::Scroll.at(UIEventPhase::Update),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Scroll(UIActionScroll {
            delta_x: 0.0,
            delta_y: 16.0,
        })),
    )
    .unwrap();
    let decoded = UIEvent::from_wire(canvas, &scroll, &[]).unwrap();
    assert_eq!(decoded.event_type(), "scroll");
    assert_eq!(decoded.scroll_delta(), Some([0.0, 16.0]));
}

#[test]
fn dispatch_methods_honor_cancelable_passive_and_propagation_flags() {
    let canvas = Entity::new(1, 1);
    let target = UIElementId::new(1, 1);
    let click = UIEventRecord::new(
        1,
        2,
        3,
        target,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Pointer(facts())),
    )
    .unwrap();

    let mut passive = UIEvent::from_wire(canvas, &click, &[])
        .unwrap()
        .with_dispatch_state(true, PropagationOutcome::default());
    passive.prevent_default();
    assert!(!passive.default_prevented());
    assert_eq!(passive.dispatch_phase(), UIDispatchPhase::Target);

    let mut active = UIEvent::from_wire(canvas, &click, &[])
        .unwrap()
        .with_dispatch_state(false, PropagationOutcome::default());
    active.prevent_default();
    active.stop_propagation();
    assert!(active.default_prevented());
    assert!(active.propagation_outcome().propagation_stopped);
    assert!(!active.propagation_outcome().immediate_propagation_stopped);
    active.stop_immediate_propagation();
    assert!(active.propagation_outcome().immediate_propagation_stopped);
}

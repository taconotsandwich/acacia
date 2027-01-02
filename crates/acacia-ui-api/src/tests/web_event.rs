use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector2};
use acacia_events::{PropagationOutcome, entity_to_u64};

use crate::action::{
    UIActionCommand, UIActionDrag, UIActionKey, UIActionPayloadData, UIActionPopup, UIActionScroll, UIActionWheel,
    UIDispatchPhase, UIEventId, UIEventKey, UIEventPhase,
};
use crate::engine::{
    UIActionEventInit, event_from_action, event_propagation_outcome, event_sequence, event_with_dispatch_state,
};
use crate::event_codec::{decode_ui_event, encode_ui_event};
use crate::ids::{UIActionId, UIPointerId, UIPropertyId};
use crate::input::{
    UIActionModifiers, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerType, UIWheelDeltaMode,
};
use crate::navigation::UIPopupReason;
use crate::value::{UICollectionKey, UIValue};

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
        pressure: 1.0,
        click_count: 2,
    }
}

#[test]
fn pointer_keyboard_focus_input_wheel_drag_toggle_command_and_scroll_round_trip_through_event_codec() {
    let canvas = Entity::new(1, 1);
    let target = Entity::new(9, 1);
    let make = |key: UIEventKey,
                modifiers: UIActionModifiers,
                authored: &str,
                collection: Option<(Entity, UICollectionKey)>,
                payload: UIActionPayloadData| {
        let (view, col_key) = match collection {
            Some((v, k)) => (Some(v), Some(k)),
            None => (None, None),
        };
        let event = event_from_action(UIActionEventInit {
            canvas,
            frame: 10,
            sequence: 20,
            window: acacia_core::engine::window_id_from_raw(3),
            target,
            current_target: target,
            dispatch_phase: UIDispatchPhase::Target,
            key,
            modifiers,
            authored_id: authored.to_owned(),
            collection_view: view,
            collection_key: col_key,
            payload: &payload,
        })
        .unwrap();
        let encoded = encode_ui_event(&event).unwrap();
        let decoded = decode_ui_event(&encoded, None, None, None).unwrap();
        assert_eq!(decoded, event);
        decoded
    };

    let decoded = make(
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::SHIFT,
        "btn",
        Some((Entity::new(5, 1), UICollectionKey::Text("row-1".into()))),
        UIActionPayloadData::Pointer(facts()),
    );
    assert_eq!(decoded.event_type(), "click");
    assert_eq!(decoded.authored_id(), "btn");
    assert_eq!(decoded.frame(), 10);
    assert_eq!(event_sequence(&decoded), 20);
    assert!(decoded.bubbles());
    assert!(decoded.cancelable());
    assert_eq!(decoded.collection_view(), Some(Entity::new(5, 1)));
    assert_eq!(decoded.collection_key(), Some(&UICollectionKey::Text("row-1".into())));
    let ptr = decoded.as_pointer().unwrap();
    assert_eq!(ptr.client_x, 12.0);
    assert_eq!(ptr.click_count, 2);

    let decoded = make(
        UIEventKey::key("Enter", UIEventPhase::Start),
        UIActionModifiers::CONTROL,
        "",
        None,
        UIActionPayloadData::Key(UIActionKey {
            key: "Enter".into(),
            repeat: false,
        }),
    );
    assert_eq!(decoded.event_type(), "keydown");
    let kb = decoded.as_keyboard().unwrap();
    assert_eq!(kb.key, "Enter");
    assert!(kb.ctrl_key);
    assert!(!kb.shift_key);
    assert!(!kb.repeat);

    let decoded = make(
        UIEventKey::key("Enter", UIEventPhase::Start),
        UIActionModifiers::NONE,
        "",
        None,
        UIActionPayloadData::Key(UIActionKey {
            key: "Enter".into(),
            repeat: true,
        }),
    );
    let kb = decoded.as_keyboard().unwrap();
    assert!(kb.repeat);
    assert!(!kb.shift_key && !kb.ctrl_key && !kb.alt_key && !kb.meta_key);

    let decoded = make(
        UIEventId::Focus.at(UIEventPhase::Start),
        UIActionModifiers::NONE,
        "",
        None,
        UIActionPayloadData::Focus(entity_to_u64(Entity::new(2, 1))),
    );
    assert_eq!(decoded.event_type(), "focus");
    assert!(!decoded.bubbles());
    assert_eq!(decoded.as_focus().unwrap().related_target, Some(Entity::new(2, 1)));

    let decoded = make(
        UIEventKey::change(UIPropertyId::TEXT),
        UIActionModifiers::NONE,
        "",
        None,
        UIActionPayloadData::Value(UIValue::Text("hi".into())),
    );
    assert_eq!(decoded.event_type(), "change");
    assert_eq!(decoded.changed(), Some(UIPropertyId::TEXT));
    assert_eq!(decoded.as_input().unwrap().value, UIValue::Text("hi".into()));

    let decoded = make(
        UIEventId::Wheel.at(UIEventPhase::End),
        UIActionModifiers::NONE,
        "",
        None,
        UIActionPayloadData::Wheel(UIActionWheel {
            facts: facts(),
            delta_x: 3.0,
            delta_y: -4.0,
            delta_mode: UIWheelDeltaMode::Line,
        }),
    );
    assert_eq!(decoded.event_type(), "wheel");
    assert_eq!(decoded.as_wheel().unwrap().delta_y, -4.0);

    let decoded = make(
        UIEventId::Drag.at(UIEventPhase::Start),
        UIActionModifiers::NONE,
        "",
        None,
        UIActionPayloadData::Drag(UIActionDrag {
            source: entity_to_u64(target),
            target: 0,
            facts: facts(),
            value: UIValue::Integer(7),
        }),
    );
    assert_eq!(decoded.event_type(), "dragstart");
    assert_eq!(decoded.as_drag().unwrap().value, UIValue::Integer(7));

    let decoded = make(
        UIEventId::Popup.at(UIEventPhase::Start),
        UIActionModifiers::NONE,
        "",
        None,
        UIActionPayloadData::Popup(UIActionPopup {
            popup: entity_to_u64(target),
            reason: UIPopupReason::Escape,
        }),
    );
    assert_eq!(decoded.event_type(), "toggle");
    assert!(decoded.as_toggle().unwrap().is_open);

    let decoded = make(
        UIEventId::Command.at(UIEventPhase::End),
        UIActionModifiers::NONE,
        "",
        None,
        UIActionPayloadData::Command(UIActionCommand {
            action: UIActionId::from_name("--go"),
            argument: Some(UIValue::Integer(42)),
        }),
    );
    assert_eq!(decoded.event_type(), "command");
    assert_eq!(decoded.as_command().unwrap().command, UIActionId::from_name("--go"));
    assert_eq!(decoded.as_command().unwrap().argument, Some(UIValue::Integer(42)));

    let decoded = make(
        UIEventId::Scroll.at(UIEventPhase::Update),
        UIActionModifiers::NONE,
        "",
        None,
        UIActionPayloadData::Scroll(UIActionScroll {
            delta_x: 0.0,
            delta_y: 16.0,
        }),
    );
    assert_eq!(decoded.event_type(), "scroll");
    assert_eq!(decoded.scroll_delta(), Some(Vector2::new(0.0, 16.0)));
}

#[test]
fn dispatch_methods_honor_cancelable_passive_and_propagation_flags() {
    let canvas = Entity::new(1, 1);
    let target = Entity::new(1, 1);
    let click = event_from_action(UIActionEventInit {
        canvas,
        frame: 1,
        sequence: 2,
        window: acacia_core::engine::window_id_from_raw(3),
        target,
        current_target: target,
        dispatch_phase: UIDispatchPhase::Target,
        key: UIEventId::Click.at(UIEventPhase::End),
        modifiers: UIActionModifiers::NONE,
        authored_id: String::new(),
        collection_view: None,
        collection_key: None,
        payload: &UIActionPayloadData::Pointer(facts()),
    })
    .unwrap();

    let mut passive = event_with_dispatch_state(click.clone(), true, PropagationOutcome::default());
    passive.prevent_default();
    assert!(!passive.default_prevented());
    assert_eq!(passive.dispatch_phase(), UIDispatchPhase::Target);

    let mut active = event_with_dispatch_state(click, false, PropagationOutcome::default());
    active.prevent_default();
    active.stop_propagation();
    assert!(active.default_prevented());
    assert!(event_propagation_outcome(&active).propagation_stopped);
    assert!(!event_propagation_outcome(&active).immediate_propagation_stopped);
    active.stop_immediate_propagation();
    assert!(event_propagation_outcome(&active).immediate_propagation_stopped);

    let mut synthetic = crate::UIEvent::new("custom", true, true);
    let current = Entity::new(2, 1);
    crate::engine::prepare_synthetic_event(
        &mut synthetic,
        crate::engine::UISyntheticEventInit {
            canvas,
            target,
            current_target: current,
            window: acacia_core::engine::window_id_from_raw(7),
            authored_id: "btn".to_owned(),
            dispatch_phase: UIDispatchPhase::Bubble,
            passive: false,
            outcome: PropagationOutcome::default(),
        },
    );
    assert_eq!(crate::engine::event_canvas(&synthetic), canvas);
    assert_eq!(synthetic.target(), target);
    assert_eq!(synthetic.current_target(), current);
    assert_eq!(synthetic.window(), acacia_core::engine::window_id_from_raw(7));
    assert_eq!(synthetic.authored_id(), "btn");
    assert_eq!(synthetic.dispatch_phase(), UIDispatchPhase::Bubble);
    assert!(!synthetic.is_trusted());
}

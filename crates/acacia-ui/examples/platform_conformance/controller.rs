use acacia_input::{
    ActionId, ActionPhase, ActionType, ActionValue, ActionValueType, ControlBindingKind, DeviceId,
    InputContextDescriptor, InputResource, QueuedInputEvent,
    mapping::{ActionDef, ActionMap, Binding, BindingSource, ControlScheme},
    provider::{ControlInfo, DeviceInfo, MockProvider},
};
use {
    acacia_ui_api::{UiEventId, UiEventPhase, UiFocusDirection},
    acacia_ui_mount::{UiActionSink, UiDocumentStore, move_presentation_focus},
};

use super::fixture::Fixture;

const NAVIGATE_UP: ActionId = ActionId(1);
const GAMEPAD: DeviceId = DeviceId(17);

pub fn conformance(fixture: &mut Fixture) {
    fixture.ask("second", acacia_window::WindowAccessibilityRequest::Focus);
    mapped_navigation(fixture);
    fixture.frame(&[]);
    assert_eq!(
        fixture.platform().focus,
        Some(acacia_window::WindowAccessibilityNodeId(fixture.handle("first").slot))
    );
}

fn mapped_navigation(fixture: &mut Fixture) {
    let input = fixture.app.world.resource_mut::<InputResource>();
    let mut map = ActionMap::new("ui");
    map.actions.insert(
        "navigate_up".into(),
        ActionDef {
            key: "navigate_up".into(),
            name: "navigate_up".into(),
            action_type: ActionType::Button,
            value_type: ActionValueType::Button,
            action_id: NAVIGATE_UP,
        },
    );
    map.bindings.insert(
        NAVIGATE_UP,
        vec![Binding {
            id: None,
            source: BindingSource::Simple {
                path: "Gamepad/DpadUp".into(),
            },
            scheme: String::new(),
            processors: Vec::new(),
            interaction: None,
        }],
    );
    input.action_maps.maps.insert("ui".into(), map);
    input.action_maps.schemes.push(ControlScheme {
        name: "Gamepad".into(),
        requires: vec!["Gamepad".into()],
        default: false,
    });
    let context = input
        .primary_mut()
        .context_stack
        .push(InputContextDescriptor {
            name: "secondary_ui".into(),
            priority: 150,
            map: "ui".into(),
            blocking: acacia_input::InputBlocking::BoundControls,
        })
        .expect("input context should fit");

    assert_eq!(poll_and_route(fixture, Some(true)), Some(ActionPhase::Started));
    let first = fixture.handle("first");
    assert_eq!(
        fixture.state().focused_node,
        Some(fixture.state().resolve(first).unwrap())
    );
    assert_eq!(
        fixture
            .actions()
            .iter()
            .filter(
                |record| record.event.what() == (UiEventId::Focus, UiEventPhase::Start) && record.event.source == first
            )
            .count(),
        1
    );
    fixture.frame(&[]);
    assert_eq!(poll_and_route(fixture, None), None);
    assert_eq!(
        fixture.state().focused_node,
        Some(fixture.state().resolve(first).unwrap())
    );
    assert!(
        !fixture
            .actions()
            .iter()
            .any(|record| record.event.what() == (UiEventId::Focus, UiEventPhase::Start))
    );
    assert_eq!(poll_and_route(fixture, Some(false)), Some(ActionPhase::Canceled));
    assert_eq!(
        fixture.state().focused_node,
        Some(fixture.state().resolve(first).unwrap())
    );
    assert!(
        !fixture
            .actions()
            .iter()
            .any(|record| record.event.what() == (UiEventId::Focus, UiEventPhase::Start))
    );
    fixture
        .app
        .world
        .resource_mut::<InputResource>()
        .primary_mut()
        .context_stack
        .pop(context.id)
        .unwrap();
    fixture.assert_primary_untouched();
}

fn poll_and_route(fixture: &mut Fixture, pressed: Option<bool>) -> Option<ActionPhase> {
    let input = fixture.app.world.resource_mut::<InputResource>();
    let mut provider = MockProvider::with_devices(vec![DeviceInfo {
        id: GAMEPAD,
        layout: "Gamepad".into(),
        name: "Synthetic UI controller".into(),
        platform_user: None,
        controls: vec![ControlInfo::new("DpadUp", ControlBindingKind::Button)],
    }]);
    if let Some(pressed) = pressed {
        provider.enqueue(QueuedInputEvent {
            device_id: GAMEPAD,
            control_path: "Gamepad/DpadUp".into(),
            value: ActionValue::Bool(pressed),
        });
    }
    input.set_provider(Box::new(provider));
    input.poll_tick(1.0 / 60.0).unwrap();
    assert_eq!(input.primary().active_scheme.as_deref(), Some("Gamepad"));
    let action = input
        .primary()
        .pending_action_events
        .iter()
        .find(|event| event.action_id == NAVIGATE_UP)?;
    let phase = action.phase;
    assert_eq!(action.value, ActionValue::Bool(phase != ActionPhase::Canceled));
    if phase == ActionPhase::Started {
        let mut queue = fixture
            .app
            .world
            .remove_resource::<acacia_events::EngineEventQueue>()
            .unwrap();
        let mut sink = UiActionSink::new(&mut queue);
        let state = fixture
            .app
            .world
            .resource_mut::<UiDocumentStore>()
            .get_mut(fixture.secondary)
            .unwrap();
        let moved = move_presentation_focus(state, Some(&mut sink), fixture.secondary, UiFocusDirection::Up);
        assert_eq!(moved, Some(state.element_handle("first").unwrap()));
        fixture.app.world.insert_resource(queue);
    }
    Some(phase)
}

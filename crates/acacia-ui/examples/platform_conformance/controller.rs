use acacia_input::{
    ActionId, ActionPhase, ActionType, Input, InputContextDescriptor, InputControlBindingKind, InputDeviceId,
    InputValue, InputValueKind, QueuedInputEvent,
    engine::InputState,
    mapping::{ActionDef, ActionMap, Binding, BindingSource},
    provider::{ControlInfo, InputDeviceDescription, MockProvider},
};
use {
    acacia_ui_api::{UIEventId, UIEventPhase, UIFocusDirection},
    acacia_ui_mount::{UIActionSink, UIDocumentStore, move_presentation_focus},
};

use super::fixture::Fixture;

const NAVIGATE_UP: ActionId = ActionId(1);
const GAMEPAD: InputDeviceId = InputDeviceId(17);

pub fn conformance(fixture: &mut Fixture) {
    fixture.ask("second", acacia_window::WindowAccessibilityRequest::Focus);
    mapped_navigation(fixture);
    fixture.frame(&[]);
    assert_eq!(fixture.platform().focus, Some(fixture.accessibility_id("first")));
}

fn mapped_navigation(fixture: &mut Fixture) {
    let mut input = fixture.app.world.resource_mut::<Input>();
    let input = InputState::of_mut(&mut input);
    let mut map = ActionMap::new("ui");
    map.actions.insert(
        "navigate_up".into(),
        ActionDef {
            key: "navigate_up".into(),
            name: "navigate_up".into(),
            action_type: ActionType::Button,
            value_type: InputValueKind::Button,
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
    input.action_maps.schemes.push(acacia_input::engine::control_scheme_new(
        "Gamepad",
        vec!["Gamepad".into()],
        false,
    ));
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
        Some(fixture.state().resolve(&fixture.app.world, first).unwrap())
    );
    assert_eq!(
        fixture
            .actions()
            .iter()
            .filter(|record| {
                record.event.what() == (UIEventId::Focus, UIEventPhase::Start)
                    && record.event.source == acacia_events::entity_to_u64(first)
            })
            .count(),
        1
    );
    fixture.frame(&[]);
    assert_eq!(poll_and_route(fixture, None), None);
    assert_eq!(
        fixture.state().focused_node,
        Some(fixture.state().resolve(&fixture.app.world, first).unwrap())
    );
    assert!(
        !fixture
            .actions()
            .iter()
            .any(|record| record.event.what() == (UIEventId::Focus, UIEventPhase::Start))
    );
    assert_eq!(poll_and_route(fixture, Some(false)), Some(ActionPhase::Canceled));
    assert_eq!(
        fixture.state().focused_node,
        Some(fixture.state().resolve(&fixture.app.world, first).unwrap())
    );
    assert!(
        !fixture
            .actions()
            .iter()
            .any(|record| record.event.what() == (UIEventId::Focus, UIEventPhase::Start))
    );
    InputState::of_mut(&mut fixture.app.world.resource_mut::<Input>())
        .primary_mut()
        .context_stack
        .pop(acacia_input::engine::input_context_id(&context))
        .unwrap();
    fixture.assert_primary_untouched();
}

fn poll_and_route(fixture: &mut Fixture, pressed: Option<bool>) -> Option<ActionPhase> {
    let mut input = fixture.app.world.resource_mut::<Input>();
    let input = InputState::of_mut(&mut input);
    let mut provider = MockProvider::with_devices(vec![InputDeviceDescription {
        id: GAMEPAD,
        layout: "Gamepad".into(),
        name: "Synthetic UI controller".into(),
        platform_user: None,
        controls: vec![ControlInfo::new("DpadUp", InputControlBindingKind::Button)],
    }]);
    if let Some(pressed) = pressed {
        provider.enqueue(QueuedInputEvent {
            device_id: GAMEPAD,
            control_path: "Gamepad/DpadUp".into(),
            value: InputValue::Button(pressed),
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
    assert_eq!(action.value, InputValue::Button(phase != ActionPhase::Canceled));
    if phase == ActionPhase::Started {
        let mut queue = fixture
            .app
            .world
            .remove_resource::<acacia_events::EngineEventQueue>()
            .unwrap();
        let mut sink = UIActionSink::new(&mut queue);
        UIDocumentStore::with_instance_mut(&mut fixture.app.world, fixture.secondary, |world, state| {
            let moved = move_presentation_focus(world, state, Some(&mut sink), fixture.secondary, UIFocusDirection::Up);
            assert_eq!(moved, Some(state.element_handle(world, "first").unwrap()));
        })
        .unwrap();
        fixture.app.world.insert_resource(queue);
    }
    Some(phase)
}

use super::*;
use crate::plugin::action_events;

#[test]
fn keyboard_device_edges_last_for_one_poll() {
    let mut input = button_resource("Keyboard/Space", "");
    let control = ControlId(input.interner.intern("Keyboard/Space"));
    for (events, started, canceled, held) in [
        (
            vec![make_event("Keyboard/Space", InputValue::Button(true))],
            true,
            false,
            true,
        ),
        (vec![], false, false, true),
        (
            vec![make_event("Keyboard/Space", InputValue::Button(false))],
            false,
            true,
            false,
        ),
        (vec![], false, false, false),
    ] {
        poll_button_events(&mut input, events);
        assert_eq!(input.device_control_edge(InputDeviceId(0), control, true), started);
        assert_eq!(input.device_control_edge(InputDeviceId(0), control, false), canceled);
        assert_eq!(
            input.device_control_value(InputDeviceId(0), control),
            InputValue::Button(held)
        );
        assert!(!input.device_control_edge(InputDeviceId(1), control, true));
        assert!(!input.device_control_edge(InputDeviceId(1), control, false));
    }
}

#[test]
fn binding_usage_distinguishes_semantic_and_explicit_controls() {
    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Menu.actions.Confirm]
type = "Button"
[[maps.Menu.actions.Confirm.bindings]]
usage = "Submit"
[[maps.Menu.actions.Confirm.bindings]]
path = "Keyboard/Enter"
"#,
    )
    .unwrap();
    let input = crate::tests::resource_from_asset(&asset).unwrap();
    let action = input.action_maps.action_id("Menu/Confirm").unwrap();
    for (index, usage) in [(0, Some("Submit")), (1, None)] {
        let slot = input
            .binding_slot(input.primary_user(), action, "", index, crate::InputCompositePart::None)
            .unwrap();
        assert_eq!(input.binding_usage(&slot).unwrap(), usage);
    }
}

#[derive(Default)]
struct SchemeReads(Vec<Vec<(String, u64)>>);
impl Resource for SchemeReads {}

#[test]
fn scheme_publication_waits_for_the_frame_boundary_and_emits_once() {
    let mut input = InputState::new();
    let user = input.primary_user();
    input.primary_mut().pending_scheme_changes.push(ControlSchemeChanged {
        user,
        previous: crate::mapping::ControlScheme::NONE,
        current: crate::mapping::ControlScheme::named("Queued"),
        frame: 1,
    });
    let mut app = u9_event_app(input, &[]);
    app.add_resource(SchemeReads::default());
    app.add_system(
        Phase::Update,
        |mut reads: acacia_ecs::system::param::ResMut<SchemeReads>,
         events: acacia_ecs::system::param::EventReader<ControlSchemeChanged>| {
            reads.0.push(
                events
                    .read()
                    .iter()
                    .map(|event| (event.current.name.clone(), event.frame))
                    .collect(),
            );
        },
    );
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        app.world.resource::<SchemeReads>().0,
        vec![vec![], vec![("Queued".into(), 1)], vec![]]
    );
}

#[test]
fn action_publication_uses_only_current_nonwaiting_sources() {
    use crate::snapshot::{FrameActionState, FrameInput};
    for (stale_frame, stale_phase) in [(0, ActionPhase::Performed), (1, ActionPhase::Waiting)] {
        let mut input = InputState::new();
        input.poll_tick(0.125).unwrap();
        let action = ActionId(7);
        let valid = ActionPhaseEvent {
            device: Some(InputDeviceId(20)),
            order: 2,
            action_id: action,
            phase: ActionPhase::Performed,
            value: InputValue::Button(true),
            timestamp: 0.125,
            frame: 1,
        };
        input.primary_mut().pending_action_events = vec![
            ActionPhaseEvent {
                device: Some(InputDeviceId(10)),
                frame: stale_frame,
                phase: stale_phase,
                ..valid.clone()
            },
            valid,
        ];
        input.primary_mut().snapshot_history.push_back(FrameInput {
            frame: 1,
            timestamp: 0.125,
            delta_actions: vec![],
            actuated: vec![],
            actions: vec![FrameActionState {
                action_id: action,
                phase: ActionPhase::Performed,
                value: InputValue::Button(true),
            }],
        });
        let mut app = App::new();
        app.add_event::<crate::ActionEvent>();
        app.add_resource(input.into_input());
        app.add_resource(U9ActionReads::default());
        app.add_system(
            Phase::EarlyUpdate,
            |input: acacia_ecs::system::param::Res<Input>,
             mut events: acacia_ecs::system::param::EventWriter<crate::ActionEvent>| {
                action_events::publish_action_events(InputState::of(&input), &mut events);
            },
        );
        app.add_system(Phase::Update, u9_first_reader);
        app.update();
        let reads = &app.world.resource::<U9ActionReads>().first;
        assert_eq!(reads.len(), 1);
        assert_eq!(
            reads[0],
            vec![crate::ActionEvent {
                user: app.world.resource::<Input>().primary_user(),
                action,
                event: crate::InputActionEvent::Performed,
                value: InputValue::Button(true),
                device: Some(InputDeviceId(20)),
                timestamp: 0.125,
                frame: 1,
            }]
        );
    }
}

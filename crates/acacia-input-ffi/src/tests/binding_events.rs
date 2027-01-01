use super::*;
use acacia_ffi_abi::Out;

#[test]
fn managed_rebind_observation_preserves_the_rust_completion_event() {
    let asset = input_asset(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Jump]
type="Button"
[[maps.Gameplay.actions.Jump.bindings]]
path="Keyboard/Space"
"#,
    );
    let mut input = InputState::new();
    let prepared = input.prepare_asset_maps("fixture", &asset).unwrap();
    input.apply_prepared_asset_maps(prepared);
    let action = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    input.set_provider(Box::new(acacia_input::provider::MockProvider::with_keyboard_and_mouse()));
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input.into_input());
    app.add_plugin(acacia_input::InputPlugin);
    app.update();
    let handle = enter_world(&mut app.world, |_| {
        let mut key = super::super::bindings::empty_key();
        // SAFETY: `scheme_len` is 0, the documented case in which `scheme_ptr` may be null, so the
        // export reads no scheme bytes; `key` is a local borrowed exclusively for the out slot.
        let status =
            unsafe { acacia_input_binding_resolve(0, action.0, std::ptr::null(), 0, 0, 0, Out::from(&mut key)) };
        assert_eq!(status, StatusCode::Ok);
        acacia_input_rebind_start(Some(&key), 0, 0.0, 0)
    })
    .expect("no world is bound");
    assert_ne!(handle, 0);
    let mut provider = acacia_input::provider::MockProvider::with_keyboard_and_mouse();
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/Enter".into(),
        value: InputValue::Button(true),
    });
    InputState::of_mut(&mut app.world.resource_mut::<Input>()).set_provider(Box::new(provider));
    app.update();
    let mut state = crate::ffi_types::FfiInputRebindState {
        status: 0,
        candidate: 0,
        swapped: super::super::bindings::empty_key(),
    };
    let (first, second) = enter_world(&mut app.world, |_| {
        let first = acacia_input_rebind_get_state(0, handle, Out::from(&mut state));
        let second = acacia_input_rebind_get_state(0, handle, Out::from(&mut state));
        (first, second)
    })
    .expect("no world is bound");
    assert_eq!((first, second, state.status), (1, 1, 1));
    let events = app.world.read_events::<acacia_input::InputRebindFinished>().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].rebind.id(), handle);
    assert_eq!(
        events[0].status,
        acacia_input::rebind::InputRebindStatus::Completed {
            path: "Keyboard/Enter".into()
        }
    );
    drop(events);
    app.update();
    assert!(
        app.world
            .read_events::<acacia_input::InputRebindFinished>()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn rebind_start_accepts_allow_conflict_policy() {
    let asset = input_asset(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Jump]
type="Button"
[[maps.Gameplay.actions.Jump.bindings]]
path="Keyboard/Space"
"#,
    );
    let mut input = InputState::new();
    let prepared = input.prepare_asset_maps("fixture", &asset).unwrap();
    input.apply_prepared_asset_maps(prepared);
    let action = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    input.set_provider(Box::new(acacia_input::provider::MockProvider::with_keyboard_and_mouse()));
    let mut world = World::new();
    world.insert_resource(input.into_input());
    enter_world(&mut world, |_| {
        let mut key = super::super::bindings::empty_key();
        // SAFETY: `scheme_len` is 0, so `scheme_ptr` may be null; `key` is exclusively borrowed.
        let status =
            unsafe { acacia_input_binding_resolve(0, action.0, std::ptr::null(), 0, 0, 0, Out::from(&mut key)) };
        assert_eq!(status, StatusCode::Ok);
        let handle = acacia_input_rebind_start(Some(&key), 0, 0.0, 2);
        assert_ne!(handle, 0);
        assert_eq!(acacia_input_rebind_cancel(0, handle), 1);
    })
    .expect("no world is bound");
}

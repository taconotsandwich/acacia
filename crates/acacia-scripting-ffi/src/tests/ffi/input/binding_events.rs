use super::*;

#[test]
fn managed_rebind_observation_preserves_the_rust_completion_event() {
    let asset = acacia_input::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Jump]
type="Button"
[[maps.Gameplay.actions.Jump.bindings]]
path="Keyboard/Space"
"#,
    )
    .unwrap();
    let mut input = InputResource::new();
    let prepared = input.prepare_asset_maps("fixture", &asset).unwrap();
    input.apply_prepared_asset_maps(prepared);
    let action = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    input.set_provider(Box::new(
        acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input);
    app.add_plugin(acacia_input::InputPlugin);
    app.update();
    let handle = enter_world(&mut app.world, |_| {
        let mut key = MaybeUninit::uninit();
        // SAFETY: `scheme_len` is 0, the documented case in which `scheme_ptr` may be null, so the
        // export reads no scheme bytes; `key` is a local `MaybeUninit` borrowed exclusively for the
        // out slot.
        let status = unsafe {
            acacia_input_binding_resolve(0, action.0, std::ptr::null(), 0, 0, 0, Some(&mut key))
        };
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        let key = unsafe { key.assume_init() };
        acacia_input_rebind_start(Some(&key), 0, 0.0, 0)
    })
    .expect("no world is bound");
    assert_ne!(handle, 0);
    let mut provider = acacia_input::provider::MockProvider::with_keyboard_and_mouse();
    provider.enqueue(QueuedInputEvent {
        device_id: DeviceId(0),
        control_path: "Keyboard/Enter".into(),
        value: ActionValue::Bool(true),
    });
    app.world
        .resource_mut::<InputResource>()
        .set_provider(Box::new(provider));
    app.update();
    let mut state = MaybeUninit::new(acacia_scripting_core::FfiInputRebindState {
        status: 0,
        candidate: 0,
        swapped: super::super::bindings::empty_key(),
    });
    let (first, second) = enter_world(&mut app.world, |_| {
        let first = acacia_input_rebind_get_state(0, handle, Some(&mut state));
        let second = acacia_input_rebind_get_state(0, handle, Some(&mut state));
        (first, second)
    })
    .expect("no world is bound");
    // SAFETY: the slot starts initialized and the export only stores whole values.
    let state = unsafe { state.assume_init() };
    assert_eq!((first, second, state.status), (1, 1, 1));
    let events = app
        .world
        .read_events::<acacia_input::InputRebindFinished>()
        .unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].rebind.id(), handle);
    assert_eq!(
        events[0].status,
        acacia_input::rebind::RebindStatus::Completed {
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

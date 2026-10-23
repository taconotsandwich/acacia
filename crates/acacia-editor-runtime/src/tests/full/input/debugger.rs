use super::*;

#[test]
fn input_debugger_shows_a_held_action_and_its_paired_device() {
    let mut backend = input_backend();
    backend.step(1).unwrap();
    {
        let input = backend
            .session
            .as_mut()
            .unwrap()
            .app
            .world
            .resource_mut::<InputResource>();
        let primary = input.primary_user();
        input.pair(primary, DeviceId(u32::MAX)).unwrap();
        input.action_maps = acacia_input::config::InputConfig::from_asset_toml(
            r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
"#,
        )
        .unwrap()
        .build(&mut input.interner)
        .unwrap()
        .0;
    }
    backend
        .send_input(PlayInput::Keys(vec!["Space".into()]))
        .unwrap();
    backend.step(1).unwrap();
    let state = backend.input_state().unwrap();
    let keyboard = state
        .devices
        .iter()
        .find(|device| device.kind == "Keyboard")
        .unwrap();
    assert_eq!(keyboard.id, u32::MAX);
    assert_eq!(state.users[0].devices, vec![keyboard.id]);
    let jump = state
        .actions
        .iter()
        .find(|action| action.action == "Jump")
        .unwrap();
    assert_eq!(jump.user, 0);
    assert_eq!(jump.map, "Gameplay");
    assert_eq!(jump.phase, "Performed");
    assert_eq!(jump.value, "Bool(true)");
    backend.exit().unwrap();
}

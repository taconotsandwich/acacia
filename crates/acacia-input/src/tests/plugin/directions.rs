#[test]
fn directions_composite_reads_its_four_parts() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Move]
type = "Vector2"
[[maps.Gameplay.actions.Move.bindings]]
composite = "Directions"
parts = { up = "Keyboard/KeyW", down = "Keyboard/KeyS", left = "Keyboard/KeyA", right = "Keyboard/KeyD" }
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&config).unwrap();
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .unwrap();
    let action = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    input.drive_keyboard_held(&["KeyW"]);
    input.resolve_current_raw_state(0.125);
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(0.0, 1.0))
    );
    input.drive_keyboard_held(&["KeyS", "KeyA"]);
    input.resolve_current_raw_state(0.125);
    let expected = -1.0 / 2.0_f32.sqrt();
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(expected, expected))
    );
}

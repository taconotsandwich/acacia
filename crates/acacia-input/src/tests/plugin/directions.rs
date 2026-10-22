#[test]
fn directions_composite_reads_its_four_parts() {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input.maps.Gameplay.actions.Move]
type = "Vector2"
[[input.maps.Gameplay.actions.Move.bindings]]
composite = "Directions"
parts = { up = "Keyboard/W", down = "Keyboard/S", left = "Keyboard/A", right = "Keyboard/D" }
"#,
    )
    .unwrap();
    let mut input = InputResource::with_config(&config).unwrap();
    input
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .unwrap();
    let action = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    input.drive_keyboard_held(&["W"]);
    input.resolve_current_raw_state(0.125);
    assert_eq!(
        input.intent_log.current_value(action),
        ActionValue::Vector2([0.0, 1.0])
    );
    input.drive_keyboard_held(&["S", "A"]);
    input.resolve_current_raw_state(0.125);
    let expected = -1.0 / 2.0_f32.sqrt();
    assert_eq!(
        input.intent_log.current_value(action),
        ActionValue::Vector2([expected, expected])
    );
}

#[test]
fn removed_composite_names_report_the_directions_replacement() {
    for name in ["Wasd", "ArrowKeys", "DpadButtons", "Custom"] {
        let config = crate::config::InputConfig::from_toml(&format!(
            r#"
[input.maps.Gameplay.actions.Move]
type = "Vector2"
[[input.maps.Gameplay.actions.Move.bindings]]
composite = "{name}"
parts = {{ up = "Keyboard/W", down = "Keyboard/S", left = "Keyboard/A", right = "Keyboard/D" }}
"#
        ))
        .unwrap();
        let error = match InputResource::with_config(&config) {
            Ok(_) => panic!("removed composite {name} was accepted"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("Directions"), "{error}");
        assert!(error.contains("parts"), "{error}");
    }
}

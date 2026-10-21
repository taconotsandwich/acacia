fn identity_config(map: &str, map_id: &str, action: &str, action_id: &str) -> InputConfig {
    InputConfig::from_toml(&format!(
        "[input.maps.{map}]\n{map_id}\n[input.maps.{map}.actions.{action}]\ntype = \"Button\"\n{action_id}\n"
    ))
    .unwrap()
}

#[test]
fn action_id_is_independent_of_declaration_order() {
    let config = identity_config("Gameplay", "", "Jump", "");
    let mut first = ControlPathInterner::new();
    let mut second = ControlPathInterner::new();
    second.intern("Keyboard/Space");
    second.intern("Unrelated/Action");
    let (first, _, _) = config.build(&mut first).unwrap();
    let (second, _, _) = config.build(&mut second).unwrap();
    assert_eq!(
        first.maps["Gameplay"].actions["Jump"].action_id,
        second.maps["Gameplay"].actions["Jump"].action_id
    );
}

#[test]
fn id_key_keeps_the_action_id_across_a_rename() {
    let mut interner = ControlPathInterner::new();
    let (before, _, _) = identity_config("Gameplay", "", "Jump", "")
        .build(&mut interner)
        .unwrap();
    let (after, _, _) = identity_config("Gameplay", "", "Leap", "id = \"Gameplay/Jump\"")
        .build(&mut interner)
        .unwrap();
    assert_eq!(
        before.maps["Gameplay"].actions["Jump"].action_id,
        after.maps["Gameplay"].actions["Leap"].action_id
    );
}

#[test]
fn map_id_key_keeps_its_action_ids_across_a_map_rename() {
    let mut interner = ControlPathInterner::new();
    let (before, _, _) = identity_config("Gameplay", "", "Jump", "")
        .build(&mut interner)
        .unwrap();
    let (after, _, _) = identity_config("Movement", "id = \"Gameplay\"", "Jump", "")
        .build(&mut interner)
        .unwrap();
    assert_eq!(
        before.maps["Gameplay"].actions["Jump"].action_id,
        after.maps["Movement"].actions["Jump"].action_id
    );
}

#[test]
fn duplicate_action_keys_in_one_asset_are_config_errors() {
    let config = InputConfig::from_toml(
        r#"
[input.maps.Gameplay.actions.Jump]
id = "shared-action"
type = "Button"
[input.maps.Menu.actions.Confirm]
id = "shared-action"
type = "Button"
"#,
    )
    .unwrap();
    assert!(config.build(&mut ControlPathInterner::new()).is_err());
}

#[test]
fn duplicate_map_keys_in_one_asset_are_config_errors() {
    let config = InputConfig::from_toml(
        r#"
[input.maps.Gameplay]
id = "shared-map"
[input.maps.Menu]
id = "shared-map"
"#,
    )
    .unwrap();
    assert!(config.build(&mut ControlPathInterner::new()).is_err());
}

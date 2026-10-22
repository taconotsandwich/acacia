fn u7_save(input: &InputResource, user: crate::InputUser) -> String {
    input.save_binding_overrides(user).unwrap().to_toml()
}

fn u7_load(
    input: &mut InputResource,
    user: crate::InputUser,
    source: &str,
) -> (usize, Vec<String>) {
    let overrides = input.parse_binding_overrides(source);
    let count = overrides.len();
    let issues = overrides
        .issues()
        .iter()
        .map(|issue| issue.key.clone())
        .collect();
    input.load_binding_overrides(user, &overrides).unwrap();
    (count, issues)
}

fn u7_resource(action_name: &str) -> InputResource {
    u4_resource(&format!(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.{action_name}]
id="Gameplay/Jump"
type="Button"
[[maps.Gameplay.actions.{action_name}.bindings]]
id="primary/slot"
path="Keyboard/Space"
"#
    ))
}

#[test]
fn overrides_round_trip_and_report_unknown_actions_as_issues() {
    let mut input = u7_resource("Jump");
    let user = input.primary_user();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let slot = input
        .binding_slot(user, jump, "", 0, crate::InputCompositePart::None)
        .unwrap();
    input.override_binding(&slot, "Keyboard/Enter").unwrap();
    let saved = u7_save(&input, user);
    let text = format!("{saved}\n\"Unknown/Fire@#0\" = \"Keyboard/KeyQ\"\n");
    input.reset_all_bindings(user).unwrap();
    let (count, issues) = u7_load(&mut input, user, &text);
    assert_eq!(count, 1);
    assert_eq!(issues, vec!["Unknown/Fire@#0".to_owned()]);
    assert_eq!(input.binding_path(&slot).unwrap(), "Keyboard/Enter");
}

#[test]
fn renamed_action_with_id_keeps_its_overrides() {
    let mut original = u7_resource("Jump");
    let user = original.primary_user();
    let jump = original.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let slot = original
        .binding_slot(user, jump, "", 0, crate::InputCompositePart::None)
        .unwrap();
    original.override_binding(&slot, "Keyboard/Enter").unwrap();
    let saved = u7_save(&original, user);
    let mut renamed = u7_resource("Leap");
    let user = renamed.primary_user();
    let (count, issues) = u7_load(&mut renamed, user, &saved);
    assert_eq!(count, 1);
    assert!(issues.is_empty());
    let leap = renamed.action_maps.maps["Gameplay"].actions["Leap"].action_id;
    let slot = renamed
        .binding_slot(user, leap, "", 0, crate::InputCompositePart::None)
        .unwrap();
    assert_eq!(renamed.binding_path(&slot).unwrap(), "Keyboard/Enter");
    poll_button_events(
        &mut renamed,
        vec![make_event("Keyboard/Enter", ActionValue::Bool(true))],
    );
    assert!(renamed.primary().intent_log.is_pressed(leap));
}

#[test]
fn persisted_override_load_is_user_local_and_revalidates_removed_slots() {
    let mut input = u7_resource("Jump");
    let user = input.primary_user();
    let other = input.add_user().unwrap();
    let action = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let slot = input
        .binding_slot(user, action, "", 0, crate::InputCompositePart::None)
        .unwrap();
    input.override_binding(&slot, "Keyboard/Enter").unwrap();
    let saved = input.save_binding_overrides(user).unwrap();
    input.reset_all_bindings(user).unwrap();
    input.load_binding_overrides(other, &saved).unwrap();
    let other_slot = input
        .binding_slot(other, action, "", 0, crate::InputCompositePart::None)
        .unwrap();
    assert_eq!(input.binding_path(&slot).unwrap(), "Keyboard/Space");
    assert_eq!(input.binding_path(&other_slot).unwrap(), "Keyboard/Enter");
    let removal = input.prepare_asset_removal("fixture").unwrap();
    input.apply_prepared_asset_maps(removal);
    let issues = input.load_binding_overrides(user, &saved).unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].key, "Gameplay/Jump@#primary/slot");
}

#[test]
fn saved_composite_parts_and_scheme_scoped_indices_restore_without_collapsing_sources() {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Move]
type="Vector2"
[[maps.Gameplay.actions.Move.bindings]]
composite="Directions"
parts={up="Keyboard/KeyW",down="Keyboard/KeyS",left="Keyboard/KeyA",right="Keyboard/KeyD"}
"#,
    );
    let user = input.primary_user();
    let movement = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    let up = input
        .binding_slot(user, movement, "", 0, crate::InputCompositePart::Up)
        .unwrap();
    input.override_binding(&up, "Keyboard/KeyI").unwrap();
    let text = input.save_binding_overrides(user).unwrap().to_toml();
    assert!(text.contains("Gameplay/Move@#0.Up"));
    let saved = input.parse_binding_overrides(&text);
    assert!(saved.issues().is_empty());
    input.reset_all_bindings(user).unwrap();
    input.load_binding_overrides(user, &saved).unwrap();
    assert_eq!(input.binding_path(&up).unwrap(), "Keyboard/KeyI");
    let right = input
        .binding_slot(user, movement, "", 0, crate::InputCompositePart::Right)
        .unwrap();
    assert_eq!(input.binding_path(&right).unwrap(), "Keyboard/KeyD");
    let malformed = input.parse_binding_overrides("[overrides");
    assert!(malformed.is_empty());
    assert!(!malformed.issues().is_empty());
}

#[test]
fn ambiguous_saved_keys_report_issues_without_selecting_a_random_override() {
    let project = crate::config::InputConfig::from_toml(
        r#"
[input.schemes."Alt@"]
requires=["Keyboard"]
default=true
"#,
    )
    .unwrap();
    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.First]
id="Gameplay/Jump@Alt"
type="Button"
[[maps.Gameplay.actions.First.bindings]]
id="primary"
path="Keyboard/Space"
[maps.Gameplay.actions.Second]
id="Gameplay/Jump"
type="Button"
[[maps.Gameplay.actions.Second.bindings]]
id="primary"
scheme="Alt@"
path="Keyboard/KeyW"
"#,
    )
    .unwrap();
    let mut input = InputResource::with_config(&project).unwrap();
    let prepared = input.prepare_asset_maps("fixture", &asset).unwrap();
    input.apply_prepared_asset_maps(prepared);
    let user = input.primary_user();
    for (name, scheme, path) in [
        ("First", "", "Keyboard/Enter"),
        ("Second", "Alt@", "Keyboard/KeyQ"),
    ] {
        let action = input.action_maps.maps["Gameplay"].actions[name].action_id;
        let slot = input
            .binding_slot(user, action, scheme, 0, crate::InputCompositePart::None)
            .unwrap();
        input.override_binding(&slot, path).unwrap();
        if name == "First" {
            let saved = input.save_binding_overrides(user).unwrap();
            assert_eq!(saved.len(), 0);
            assert_eq!(saved.issues().len(), 1);
            assert_eq!(saved.to_toml(), "[overrides]\n");
        }
    }
    let saved = input.save_binding_overrides(user).unwrap();
    assert_eq!(saved.len(), 0);
    assert_eq!(saved.issues().len(), 1);
    assert_eq!(saved.issues()[0].key, "Gameplay/Jump@Alt@#primary");
    assert_eq!(saved.to_toml(), "[overrides]\n");
    assert_eq!(input.user(user).unwrap().binding_overrides.len(), 2);
}

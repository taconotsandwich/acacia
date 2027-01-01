use super::*;

#[test]
fn typed_layout_assets_declare_controls_for_generated_handles() {
    let body = "name = \"ProviderPad\"\ncontrols = [{ name = \"Paddle\", value = \"button\" }]\n";
    let mut layouts = Layouts::builtin();
    assert!(layouts.add(body).is_err());
    assert!(layouts.add(&format!("type = \"OtherAsset\"\n{body}")).is_err());
    layouts
        .add(&format!("type = \"acacia.input.inputdevicelayout\"\n{body}"))
        .unwrap();
    assert!(layouts.declares("ProviderPad/Paddle"));
}

#[test]
fn an_action_declares_its_value_type_as_csharp_names_it() {
    let maps = read_maps(
        r#"
[maps.Gameplay.actions.Jump]
type = "Button"
[maps.Gameplay.actions.Look]
type = "PassThrough"
[maps.Gameplay.actions.Aim]
type = "Vector2"
value = "Pose"
[maps.Gameplay.actions.Swipe]
type = "PassThrough"
value = "CardSwipe"
[maps.Gameplay.actions.Raw]
type = "Axis"
value = "None"
"#,
        &Layouts::builtin(),
    )
    .unwrap();
    let value_type = |name: &str| {
        maps[0]
            .actions
            .iter()
            .find(|action| action.name == name)
            .map(|action| action.value_type.clone())
            .unwrap()
    };
    assert_eq!(value_type("Jump"), (1, "Button".to_owned()));
    assert_eq!(value_type("Look"), (0, "Value".to_owned()));
    assert_eq!(value_type("Aim"), (6, "Pose".to_owned()));
    assert_eq!(value_type("Swipe"), (255, "CardSwipe".to_owned()));
    assert_eq!(value_type("Raw"), (0, "Value".to_owned()));
}

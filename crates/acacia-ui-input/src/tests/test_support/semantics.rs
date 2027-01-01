/// Press and release the left button at the centre of `selector`'s box.
pub fn click(world: &mut World, entity: acacia_core::Entity, selector: &str) {
    let node = node_index(world, entity, selector);
    let rect = canvas(world, entity)
        .layout_rect(world, node)
        .unwrap_or_else(|| panic!("{selector} should be laid out"));
    let centre = [rect.x() + rect.width() / 2.0, rect.y() + rect.height() / 2.0];
    pointer_frame(world, centre, &["LeftButton"]);
    pointer_frame(world, centre, &[] as &[&str]);
}

pub fn control_state_and_value_are_the_mounted_state_input_drives() {
    let (mut world, entity) = input_canvas(CONTROL_DOC, 300, 200);
    let tree = semantics(&mut world, entity);

    let mute = named(&tree, "mute");
    assert_eq!(mute.role, UISemanticRole::CheckBox);
    assert_eq!(mute.value, UISemanticValue::Toggle(false));
    assert!(!mute.state.checked);

    let volume = named(&tree, "volume");
    assert_eq!(volume.role, UISemanticRole::Slider);
    assert_eq!(
        volume.value,
        UISemanticValue::Number {
            value: 4.0,
            min: 0.0,
            max: 10.0,
        }
    );

    // A text input's text is its value, never its name.
    let name = named(&tree, "name");
    assert_eq!(name.role, UISemanticRole::TextInput);
    assert_eq!(name.value, UISemanticValue::Text(String::new()));

    // Clicking the toggle changes mounted state, and the derivation follows it
    // without the document being rewritten.
    click(&mut world, entity, "#mute");
    let tree = semantics(&mut world, entity);
    let mute = named(&tree, "mute");
    assert_eq!(mute.value, UISemanticValue::Toggle(true));
    assert!(mute.state.checked);
}

// What a mounted document means to a reader that cannot see it.
//
// The tree is derived from the same mounted state the pointer and keyboard
// paths drive, so these build a real canvas, drive it the ordinary way, and
// then read what the derivation made of it.

use acacia_ui_mount::semantics::{UiSemanticRole, UiSemanticValue};

/// Press and release the left button at the centre of `selector`'s box.
pub(in crate::systems) fn click(world: &mut World, entity: acacia_core::Entity, selector: &str) {
    let node = node_index(world, entity, selector);
    let rect = canvas(world, entity)
        .layout_rect(node)
        .unwrap_or_else(|| panic!("{selector} should be laid out"));
    let centre = [rect.x + rect.width / 2.0, rect.y + rect.height / 2.0];
    pointer_frame(world, centre, &["LeftButton"]);
    pointer_frame(world, centre, &[] as &[&str]);
}

#[test]
pub(in crate::systems) fn control_state_and_value_are_the_mounted_state_input_drives() {
    let (mut world, entity) = input_canvas(CONTROL_DOC, 300, 200);
    let tree = semantics(&mut world, entity);

    let mute = named(&tree, "mute");
    assert_eq!(mute.role, UiSemanticRole::CheckBox);
    assert_eq!(mute.value, UiSemanticValue::Toggle(false));
    assert!(!mute.state.checked);

    let volume = named(&tree, "volume");
    assert_eq!(volume.role, UiSemanticRole::Slider);
    assert_eq!(
        volume.value,
        UiSemanticValue::Number {
            value: 4.0,
            min: 0.0,
            max: 10.0,
        }
    );

    // A text input's text is its value, never its name.
    let name = named(&tree, "name");
    assert_eq!(name.role, UiSemanticRole::TextInput);
    assert_eq!(name.value, UiSemanticValue::Text(String::new()));

    // Clicking the toggle changes mounted state, and the derivation follows it
    // without the document being rewritten.
    click(&mut world, entity, "#mute");
    let tree = semantics(&mut world, entity);
    let mute = named(&tree, "mute");
    assert_eq!(mute.value, UiSemanticValue::Toggle(true));
    assert!(mute.state.checked);
}

#[test]
fn focus_and_typed_text_are_reported_where_the_ordinary_paths_put_them() {
    let (mut world, entity) = input_canvas(CONTROL_DOC, 300, 200);
    assert_eq!(semantics(&mut world, entity).focus, None);

    let input = node_index(&world, entity, "#name");
    let rect = canvas(&world, entity)
        .layout_rect(input)
        .expect("the input is laid out");
    let centre = [rect.x + rect.width / 2.0, rect.y + rect.height / 2.0];
    pointer_frame(&mut world, centre, &["LeftButton"]);
    type_frame(&mut world, centre, "hi");

    let tree = semantics(&mut world, entity);
    let name = named(&tree, "name");
    assert_eq!(tree.focus, Some(name.id));
    assert!(name.state.focused);
    assert_eq!(name.value, UiSemanticValue::Text("hi".to_owned()));
}

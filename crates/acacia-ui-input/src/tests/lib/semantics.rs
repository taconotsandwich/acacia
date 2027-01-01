// What a mounted document means to a reader that cannot see it.
//
// The tree is derived from the same mounted state the pointer and keyboard
// paths drive, so these build a real canvas, drive it the ordinary way, and
// then read what the derivation made of it.

use acacia_ui_mount::semantics::UISemanticValue;

#[test]
pub(crate) fn control_state_and_value_are_the_mounted_state_input_drives() {
    crate::test_support::control_state_and_value_are_the_mounted_state_input_drives();
}

#[test]
fn focus_and_typed_text_are_reported_where_the_ordinary_paths_put_them() {
    let (mut world, entity) = input_canvas(CONTROL_DOC, 300, 200);
    assert_eq!(semantics(&mut world, entity).focus, None);

    let input = node_index(&world, entity, "#name");
    let rect = canvas(&world, entity)
        .layout_rect(&world, input)
        .expect("the input is laid out");
    let centre = [rect.x() + rect.width() / 2.0, rect.y() + rect.height() / 2.0];
    pointer_frame(&mut world, centre, &["LeftButton"]);
    type_frame(&mut world, centre, "hi");

    let tree = semantics(&mut world, entity);
    let name = named(&tree, "name");
    assert_eq!(tree.focus, Some(name.id));
    assert!(name.state.focused);
    assert_eq!(name.value, UISemanticValue::Text("hi".to_owned()));
}

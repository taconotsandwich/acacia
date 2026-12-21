#[test]
fn a_shifted_press_on_a_field_extends_its_selection_from_the_caret() {
    let (mut world, entity) = input_canvas(FIELD_AND_BOX_DOC, 300, 100);
    pointer_frame(&mut world, IN_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIELD, &[]);
    type_frame(&mut world, IN_FIELD, "abcdef");
    key_frame(&mut world, IN_FIELD, &[]);
    settle_documents(&mut world);
    assert_eq!(canvas(&world, entity).selection(&world).range(), 6..6);

    // Pressed at the field's leading edge with shift held: the caret moves to
    // the start, and the end it left stays where it was.
    let leading = [1.0, IN_FIELD[1]];
    drive_window_pointer(&mut world, leading, &["LeftButton"]);
    window_keys(&mut world, PRIMARY_WINDOW_ID, &["ShiftLeft"]);
    interaction_frame(&mut world);
    let selection = canvas(&world, entity).selection(&world);
    assert_eq!(selection.range(), 0..6);
    assert_eq!(selection.caret(), 0);
}

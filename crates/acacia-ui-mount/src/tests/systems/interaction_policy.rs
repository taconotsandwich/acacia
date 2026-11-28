

#[test]
fn an_overlay_that_says_nothing_catches_the_pointer_itself() {
    let document = overlay_document("", "");
    let (world, entity) = input_canvas(&document, 200, 200);
    let inside = node_index(&world, entity, "#inside");
    let overlay = node_index(&world, entity, "#overlay");
    assert_eq!(
        reached(&document),
        (Some(inside), Some(overlay)),
        "`auto` is the initial value, so the topmost box under the pointer wins"
    );
}

#[test]
fn a_box_none_overlay_lets_the_pointer_reach_what_it_holds() {
    let document = overlay_document("pointer-events: box-none;", "");
    let (world, entity) = input_canvas(&document, 200, 200);
    let inside = node_index(&world, entity, "#inside");
    let under = node_index(&world, entity, "#under");
    assert_eq!(
        reached(&document),
        (Some(inside), Some(under)),
        "the overlay passes the pointer through itself and not through its children"
    );
}

#[test]
fn a_box_only_overlay_answers_for_everything_drawn_inside_it() {
    let document = overlay_document("pointer-events: box-only;", "");
    let (world, entity) = input_canvas(&document, 200, 200);
    let overlay = node_index(&world, entity, "#overlay");
    assert_eq!(
        reached(&document),
        (Some(overlay), Some(overlay)),
        "the overlay catches the pointer for its whole area, children included"
    );
}

#[test]
fn nothing_inside_a_box_that_catches_nothing_can_be_reached() {
    let document = overlay_document("pointer-events: none;", "");
    let (world, entity) = input_canvas(&document, 200, 200);
    let under = node_index(&world, entity, "#under");
    assert_eq!(reached(&document), (Some(under), Some(under)));

    // The value answers for the subtree, so a descendant cannot let itself be
    // reached through a box that lets nothing through. `box-none` is how an
    // author asks for a box that passes the pointer to its children.
    let document = overlay_document("pointer-events: none;", "pointer-events: auto;");
    assert_eq!(reached(&document), (Some(under), Some(under)));
}

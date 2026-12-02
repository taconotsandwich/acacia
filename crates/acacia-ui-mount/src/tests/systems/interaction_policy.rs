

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
fn pointer_events_none_lets_overlay_pass_through_to_element_underneath() {
    let document = overlay_document("pointer-events: none;", "");
    let (world, entity) = input_canvas(&document, 200, 200);
    let under = node_index(&world, entity, "#under");
    assert_eq!(
        reached(&document),
        (Some(under), Some(under)),
        "inherited pointer-events: none skips both overlay and unstyled descendants"
    );
}

#[test]
fn pointer_events_auto_descendant_inside_none_parent_remains_hittable() {
    let document = overlay_document("pointer-events: none;", "pointer-events: auto;");
    let (world, entity) = input_canvas(&document, 200, 200);
    let inside = node_index(&world, entity, "#inside");
    let under = node_index(&world, entity, "#under");
    assert_eq!(
        reached(&document),
        (Some(inside), Some(under)),
        "pointer-events: auto overrides inherited none on descendants while parent stays transparent"
    );
}

#[test]
fn pointer_events_auto_parent_with_none_descendants_catches_only_parent_box() {
    let document = overlay_document("pointer-events: auto;", "pointer-events: none;");
    let (world, entity) = input_canvas(&document, 200, 200);
    let overlay = node_index(&world, entity, "#overlay");
    assert_eq!(
        reached(&document),
        (Some(overlay), Some(overlay)),
        "explicit pointer-events: none on children routes hits back to the parent box"
    );
}

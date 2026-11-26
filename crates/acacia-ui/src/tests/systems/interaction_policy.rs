// What a document may say about the pointer: which boxes it may reach, and what
// it may select once it is there. Both policies are authored in style and read
// while routing, so these tests drive real frames rather than calling the
// policies directly -- an accepted value that no route consults would pass a
// parser test and fail here.

/// An overlay covering the whole canvas over a box that also covers it, with a
/// smaller box inside the overlay. `{policy}` is what the overlay says about
/// the pointer.
fn overlay_document(policy: &str, inside: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#under {{ position: absolute; left: 0; top: 0; width: 200px; height: 200px; }}
#overlay {{ position: absolute; left: 0; top: 0; width: 200px; height: 200px; {policy} }}
#inside {{ position: absolute; left: 0; top: 0; width: 100px; height: 100px; {inside} }}
</style></head><body><div id="under"></div>
<div id="overlay"><div id="inside"></div></div></body></html>"#
    )
}

/// Where each box in [`overlay_document`] is alone: over the inner box, and
/// over the overlay past it.
const OVER_INSIDE: [f32; 2] = [50.0, 50.0];
const PAST_INSIDE: [f32; 2] = [150.0, 150.0];

/// What the pointer reaches at both points of `document`.
fn reached(document: &str) -> (Option<u32>, Option<u32>) {
    let (world, entity) = input_canvas(document, 200, 200);
    let state = canvas(&world, entity);
    (
        hit_test_canvas_at(&state, OVER_INSIDE),
        hit_test_canvas_at(&state, PAST_INSIDE),
    )
}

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

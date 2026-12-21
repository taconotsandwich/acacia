// What a document may say about the pointer: which boxes it may reach, and what
// it may select once it is there. Both policies are authored in style and read
// while routing, so these tests drive real frames rather than calling the
// policies directly -- an accepted value that no route consults would pass a
// parser test and fail here.

/// An overlay covering the whole canvas over a box that also covers it, with a
/// smaller box inside the overlay. `{policy}` is what the overlay says about
/// the pointer.
pub fn overlay_document(policy: &str, inside: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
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
pub const OVER_INSIDE: [f32; 2] = [50.0, 50.0];
pub const PAST_INSIDE: [f32; 2] = [150.0, 150.0];

/// What the pointer reaches at both points of `document`.
pub fn reached(document: &str) -> (Option<acacia_core::Entity>, Option<acacia_core::Entity>) {
    let (world, entity) = input_canvas(document, 200, 200);
    let state = canvas(&world, entity);
    (
        hit_test_canvas_at(&world, &state, OVER_INSIDE),
        hit_test_canvas_at(&world, &state, PAST_INSIDE),
    )
}

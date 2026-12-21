/// The pointer is answered from the shape, so a corner the circle cut away is
/// not reachable even though it is inside the box and inside its scissor.
pub fn the_pointer_stops_at_the_shapes_edge() {
    let (world, entity) = clip_path_canvas("circle(50px at 50px 50px)");
    let shape = node_index(&world, entity, "#shape");
    let state = canvas(&world, entity);

    for (point, reachable) in [
        ([50.0, 50.0], true),
        ([50.0, 1.0], true),
        ([99.0, 50.0], true),
        ([5.0, 5.0], false),
        ([95.0, 95.0], false),
    ] {
        assert_eq!(
            hit_test_canvas_at(&world, &state, point) == Some(shape),
            reachable,
            "{point:?} against a circle of radius 50 at 50,50"
        );
    }
}
// A clip path cuts the box it is set on and everything inside it. Paint states
// the shape once, in the same tree a rectangular clip goes into, and hit
// testing reads that shape rather than whatever the renderer drew it with -- so
// the pointer stops exactly at the edge the screen shows.

/// One absolutely placed box, clipped to `clip_path`, painting a background so
/// it produces exactly one batch.
pub(crate) fn clip_path_canvas(clip_path: &str) -> (World, acacia_core::Entity) {
    clipped_canvas(&format!(
        concat!(
            "<style>#shape {{ left: 0; top: 0; width: 100px; height: 100px;",
            " clip-path: {}; background-color: #ff0000; }}</style>",
            "<div id=\"shape\"></div>"
        ),
        clip_path
    ))
}

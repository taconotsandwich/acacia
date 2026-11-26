// Clipping is nested, so the frame states each box's clip once, in one tree,
// and a draw batch or a hit test names the node it sits under. What the
// scissor cuts and what the pointer reaches are then the same answer read
// twice.

/// Hit testing walks the same tree the batches name, so the pointer reaches a
/// box exactly where its scissor lets it paint and nowhere else.
#[test]
fn the_pointer_stops_where_the_scissor_does() {
    let (world, entity) = clipped_canvas(NESTED);
    let inner = node_index(&world, entity, "#inner");
    let scissor = {
        let draw_list = world.resource::<UiDrawList>();
        draw_list
            .scissor(&draw_list.batches[1])
            .expect("the inner box is clipped")
    };

    let state = canvas(&world, entity);
    // Every probe is inside the inner box's own border box, so the only thing
    // that can turn one away is the clip it sits under.
    for point in [
        [60.0, 60.0],
        [95.0, 95.0],
        [120.0, 60.0],
        [60.0, 120.0],
        [140.0, 140.0],
    ] {
        let painted = point[0] > scissor[0] as f32
            && point[0] < (scissor[0] + scissor[2]) as f32
            && point[1] > scissor[1] as f32
            && point[1] < (scissor[1] + scissor[3]) as f32;
        assert_eq!(
            hit_test_canvas_at(&state, point) == Some(inner),
            painted,
            "{point:?} against scissor {scissor:?}"
        );
    }
}

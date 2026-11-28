// A box tilted out of the plane is drawn into its parent's plane through the
// eye its parent's `perspective` puts in front of it. These tests pin that the
// pointer meets the box where the tilt and the eye draw it: by the ray through
// the pointer rather than by the box's rectangle, never behind the eye, and
// never on a back the author hid.

/// The card's instances stay the rectangle it was laid out as, and its batch
/// carries the projective matrix that foreshortens them: a `w` row of its own,
/// which takes the top-left corner to where the near edge is drawn.
#[test]
fn a_tilted_box_is_drawn_through_a_matrix_with_a_w_row() {
    let (mut world, _entity) = input_canvas(
        &stage_doc("perspective: 300px;", "transform: rotateY(60deg);"),
        400,
        300,
    );
    ui_paint_system(&mut world);

    let list = world.resource::<UiDrawList>();
    let tilted: Vec<_> = list
        .batches
        .iter()
        .filter_map(|batch| batch.transform)
        .collect();
    assert_eq!(tilted.len(), 1, "only the card is tilted: {tilted:?}");
    let matrix = acacia_ui_style::Transform::from_matrix(tilted[0]);
    assert!(matrix.affine().is_none(), "the batch is drawn through perspective");
    let [x, y] = matrix.apply([150.0, 125.0]);
    assert!(
        (x - 170.78).abs() < 1.0e-2 && (y - 120.78).abs() < 1.0e-2,
        "the top-left corner is drawn at the near edge, not at ({x}, {y})"
    );
}

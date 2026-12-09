#[test]
pub(crate) fn authored_path_repaints_after_attribute_changes_and_keeps_canvas_state() {
    crate::test_support::vector_path::authored_path_repaints_after_attribute_changes_and_keeps_canvas_state();
}

/// `fill` paints the inside of the path by `fill-rule`, and the stroke is
/// drawn after it so it lies on top; a path with no fill is a stroke alone.
#[test]
pub(crate) fn a_filled_path_paints_its_inside_under_its_stroke() {
    crate::test_support::vector_path::a_filled_path_paints_its_inside_under_its_stroke();
}

#[test]
pub(crate) fn a_default_svg_path_fills_black_with_no_stroke() {
    crate::test_support::vector_path::a_default_svg_path_fills_black_with_no_stroke();
}

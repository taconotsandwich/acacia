/// Shapes paint in the order the script handed them over, from the element's
/// own top left, and text is set in the atlas and painted over them.
#[test]
pub(crate) fn a_draw_list_paints_its_shapes_in_order_and_its_text_over_them() {
    crate::test_support::draw_list::a_draw_list_paints_its_shapes_in_order_and_its_text_over_them();
}

/// A draw list holds no font of its own, so its text is set again when the
/// element's font changes.
#[test]
pub(crate) fn draw_list_text_follows_the_element_font() {
    crate::test_support::draw_list::draw_list_text_follows_the_element_font();
}

/// An empty list draws nothing, and handing over the list the element already
/// holds changes nothing.
#[test]
pub(crate) fn an_empty_list_clears_what_the_element_drew() {
    crate::test_support::draw_list::an_empty_list_clears_what_the_element_drew();
}

#[test]
pub(crate) fn draw_list_text_wraps_within_positive_bounds_width() {
    crate::test_support::draw_list::draw_list_text_wraps_within_positive_bounds_width();
}

#[test]
pub(crate) fn draw_list_text_snaps_normal_line_height_to_device_pixels() {
    crate::test_support::draw_list::draw_list_text_snaps_normal_line_height_to_device_pixels();
}

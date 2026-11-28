// -----------------------------------------------------------------------
// The states a running interface is in, as the mounted tree answers them
// -----------------------------------------------------------------------
//
// A presentation state is a question about the document as it is right now, so
// each of these drives the runtime into the state and reads back the style the
// rules gave it. The invalidation is half the point: a state that changes
// without a restyle is a rule that stopped being true and kept painting.

#[test]
pub(crate) fn focus_from_the_pointer_is_advertised_only_by_a_control_that_takes_typing() {
    crate::test_support::focus_from_the_pointer_is_advertised_only_by_a_control_that_takes_typing();
}

#[test]
pub(crate) fn focus_within_is_answered_by_every_element_the_focus_is_inside() {
    crate::test_support::focus_within_is_answered_by_every_element_the_focus_is_inside();
}

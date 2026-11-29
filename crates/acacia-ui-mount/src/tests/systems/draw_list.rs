/// Only a `<ui-draw>` element holds a draw list, and a list paint could not
/// draw is refused whole, leaving what the element drew before.
#[test]
pub(in crate::systems) fn only_a_ui_draw_element_takes_a_list_it_can_draw() {
    crate::test_support::systems::draw_list::only_a_ui_draw_element_takes_a_list_it_can_draw();
}

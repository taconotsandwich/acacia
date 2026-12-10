//! Layout events: an element that asks for them hears that its canvas was laid
//! out, and an element that did not ask hears nothing.

use super::*;

#[test]
fn the_frame_a_document_mounts_tells_its_listener_it_was_laid_out() {
    let (world, entity) = input_canvas(PAGE, 200, 200);
    let outer = node_index(&world, entity, "#outer");
    assert_eq!(layout_records(&world), [outer]);
}

#[test]
fn a_listener_hears_its_canvas_laid_out_again() {
    let (mut world, entity) = input_canvas(PAGE, 200, 200);
    let outer = node_index(&world, entity, "#outer");
    widen(&mut world, entity);
    assert_eq!(
        laid_out(&mut world),
        [outer],
        "the listener hears it, and the box below it, which asked for clicks, \
         does not"
    );
}

#[test]
fn a_frame_that_lays_nothing_out_says_nothing() {
    let (mut world, _) = input_canvas(PAGE, 200, 200);
    assert_eq!(laid_out(&mut world), Vec::<u32>::new());
}

#[test]
fn a_canvas_no_element_listens_on_publishes_no_layout_events() {
    let page = PAGE.replace(r#" acacia-on="layout""#, "");
    let (mut world, entity) = input_canvas(&page, 200, 200);
    assert_eq!(layout_records(&world), Vec::<u32>::new());
    widen(&mut world, entity);
    assert_eq!(laid_out(&mut world), Vec::<u32>::new());
}

use crate::test_support::systems::layout_events::{PAGE, laid_out, layout_records, widen};

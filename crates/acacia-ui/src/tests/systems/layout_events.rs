//! Layout events: an element that asks for them hears that its canvas was laid
//! out, and an element that did not ask hears nothing.

use super::*;

/// `#outer` listens for layout and `#box`, inside it, for clicks alone.
/// `#box` grows while it carries `wide`.
const PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#box { width: 10px; height: 10px; }
#box.wide { width: 40px; }
</style></head><body><div id="outer" data-on="layout"><div id="box" data-on="click"></div></div></body></html>"#;

/// Where each layout record the stream's current frame holds was delivered.
fn layout_records(world: &World) -> Vec<u32> {
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.event == UiEventId::Layout)
        .map(|record| {
            assert_eq!(
                record.event.phase,
                UiEventPhase::End,
                "layout publishes its end alone"
            );
            record.node
        })
        .collect()
}

/// Run the style and layout passes of a new frame and answer where each
/// layout record it published was delivered.
fn laid_out(world: &mut World) -> Vec<u32> {
    world.resource_mut::<UiActionStream>().begin_frame();
    ui_style_resolution_system(world);
    ui_layout_system(world);
    layout_records(world)
}

fn widen(world: &mut World, entity: acacia_core::Entity) {
    let boxed = node_index(world, entity, "#box");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
        .write_class_at(boxed, "wide", true);
}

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
    let page = PAGE.replace(r#" data-on="layout""#, "");
    let (mut world, entity) = input_canvas(&page, 200, 200);
    assert_eq!(layout_records(&world), Vec::<u32>::new());
    widen(&mut world, entity);
    assert_eq!(laid_out(&mut world), Vec::<u32>::new());
}

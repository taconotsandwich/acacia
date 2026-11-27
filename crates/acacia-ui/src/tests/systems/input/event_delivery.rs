//! Which elements a published action reaches: the one it happened at, and the
//! ancestors that asked to hear it.

use super::*;
use acacia_ui_api::UiElementId;
use acacia_window::WindowInputFrames;

/// Mount three nested elements, each carrying the event attributes given for
/// it, outermost first.
fn nested(attributes: [&str; 3]) -> (World, [u32; 3]) {
    let [outer, middle, inner] = attributes;
    let markup = format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
#outer, #middle, #inner {{ width: 200px; height: 200px; }}
</style></head><body><div id="outer" {outer}><div id="middle" {middle}><div id="inner" {inner}></div></div></div></body></html>"#
    );
    let (world, entity) = input_canvas(&markup, 200, 200);
    let nodes = ["#outer", "#middle", "#inner"].map(|id| node_index(&world, entity, id));
    (world, nodes)
}

/// Click the innermost element and answer where each record of `event` was
/// delivered, with the element it names as its origin.
fn click(world: &mut World, event: UiEventId) -> Vec<(u32, UiElementId, UiElementId)> {
    for pressed in [true, false] {
        world.resource_mut::<WindowInputFrames>().drive_pointer(
            PRIMARY_WINDOW_ID,
            [10.0, 10.0],
            if pressed { &["LeftButton"] } else { &[] },
        );
    }
    route_frame(world);
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.event == event)
        .map(|record| (record.node, record.event.source, record.event.origin))
        .collect()
}

fn element(world: &World, node: u32) -> UiElementId {
    let store = world.resource::<UiDocumentStore>();
    let (_, state) = store.iter().next().unwrap();
    state.identify(node)
}

#[test]
fn an_action_reaches_only_its_own_element_when_no_ancestor_listens() {
    let (mut world, [_, _, inner]) = nested(["", "", ""]);

    let clicks = click(&mut world, UiEventId::Click);

    let inner_id = element(&world, inner);
    assert_eq!(clicks, [(inner, inner_id, inner_id)]);
}

#[test]
pub(in crate::systems) fn a_listening_ancestor_receives_a_copy_naming_where_it_happened() {
    let (mut world, [outer, _, inner]) = nested([r#"data-on="click""#, "", ""]);

    let clicks = click(&mut world, UiEventId::Click);

    let (outer_id, inner_id) = (element(&world, outer), element(&world, inner));
    assert_eq!(
        clicks,
        [(inner, inner_id, inner_id), (outer, outer_id, inner_id)]
    );
    let stream = world.resource::<UiActionStream>();
    let records: Vec<_> = stream
        .iter_with_arena()
        .filter(|(record, _)| record.event.event == UiEventId::Click)
        .collect();
    let (heard, arena) = records[1];
    assert_eq!(heard.event.payload, records[0].0.event.payload);
    assert_eq!(heard.event.sequence, records[0].0.event.sequence + 1);
    let name = heard.event.authored_id;
    let name = &arena[name.offset as usize..][..name.byte_len as usize];
    assert_eq!(name, b"outer", "a copy is addressed by its own name");
}

#[test]
fn an_ancestor_hears_only_the_events_it_named() {
    let (mut world, [_, _, inner]) = nested([r#"data-on="click""#, "", ""]);

    let presses = click(&mut world, UiEventId::Press);

    let inner_id = element(&world, inner);
    assert_eq!(
        presses,
        [(inner, inner_id, inner_id), (inner, inner_id, inner_id)],
        "a press and its release, and neither reaches the click listener"
    );
}

#[test]
fn listeners_are_reached_nearest_first() {
    let (mut world, [outer, middle, inner]) =
        nested([r#"data-on="click""#, r#"data-on="hover click""#, ""]);

    let nodes: Vec<_> = click(&mut world, UiEventId::Click)
        .into_iter()
        .map(|(node, ..)| node)
        .collect();

    assert_eq!(nodes, [inner, middle, outer]);
}

#[test]
pub(in crate::systems) fn an_element_an_event_stops_at_hears_it_and_ends_the_way_up() {
    let (mut world, [_, middle, inner]) = nested([
        r#"data-on="click""#,
        r#"data-on="click" data-on-stop="click""#,
        "",
    ]);

    let nodes: Vec<_> = click(&mut world, UiEventId::Click)
        .into_iter()
        .map(|(node, ..)| node)
        .collect();

    assert_eq!(nodes, [inner, middle]);
}

#[test]
fn an_event_that_stops_where_it_happened_reaches_no_ancestor() {
    let (mut world, [_, _, inner]) = nested([r#"data-on="click""#, "", r#"data-on-stop="click""#]);

    let nodes: Vec<_> = click(&mut world, UiEventId::Click)
        .into_iter()
        .map(|(node, ..)| node)
        .collect();

    assert_eq!(nodes, [inner]);
}

#[test]
fn an_ancestor_that_only_stops_an_event_receives_no_copy() {
    let (mut world, [_, _, inner]) = nested([r#"data-on="click""#, r#"data-on-stop="click""#, ""]);

    let nodes: Vec<_> = click(&mut world, UiEventId::Click)
        .into_iter()
        .map(|(node, ..)| node)
        .collect();

    assert_eq!(nodes, [inner]);
}

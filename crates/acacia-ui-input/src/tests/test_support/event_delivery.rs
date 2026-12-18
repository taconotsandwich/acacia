use super::*;
use acacia_ui_api::UIElementId;
use acacia_ui_mount::UIActionQueueExt;
use acacia_window::WindowInputFrames;

pub fn a_listening_ancestor_receives_a_copy_naming_where_it_happened() {
    let (mut world, [outer, _, inner]) = nested([r#"acacia-on="click""#, "", ""]);

    let clicks = click(&mut world, UIEventId::Click);

    let (outer_id, inner_id) = (element(&world, outer), element(&world, inner));
    assert_eq!(clicks, [(inner, inner_id, inner_id), (outer, outer_id, inner_id)]);
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let records: Vec<_> = stream
        .ui_actions_with_arena()
        .into_iter()
        .filter(|(record, _)| record.event.event == UIEventId::Click)
        .collect();
    let (heard, arena) = records[1];
    assert_eq!(heard.event.payload, records[0].0.event.payload);
    assert_eq!(heard.event.sequence, records[0].0.event.sequence + 1);
    let name = heard.event.authored_id;
    let name = &arena[name.offset as usize..][..name.byte_len as usize];
    assert_eq!(name, b"outer", "a copy is addressed by its own name");
}

pub fn an_element_an_event_stops_at_hears_it_and_ends_the_way_up() {
    let (mut world, [_, middle, inner]) = nested([
        r#"acacia-on="click""#,
        r#"acacia-on="click" acacia-on-stop="click""#,
        "",
    ]);

    let nodes: Vec<_> = click(&mut world, UIEventId::Click)
        .into_iter()
        .map(|(node, ..)| node)
        .collect();

    assert_eq!(nodes, [inner, middle]);
}

/// Mount three nested elements, each carrying the event attributes given for
/// it, outermost first.
pub(crate) fn nested(attributes: [&str; 3]) -> (World, [u32; 3]) {
    let [outer, middle, inner] = attributes;
    let markup = format!(
        r#"<!DOCTYPE html><html><head><style>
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
pub(crate) fn click(world: &mut World, event: UIEventId) -> Vec<(u32, UIElementId, UIElementId)> {
    for pressed in [true, false] {
        world.resource_mut::<WindowInputFrames>().drive_pointer(
            PRIMARY_WINDOW_ID,
            [10.0, 10.0],
            if pressed { &["LeftButton"] } else { &[] },
        );
    }
    route_frame(world);
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.event == event)
        .map(|record| (record.node, record.event.source, record.event.origin))
        .collect()
}

pub(crate) fn element(world: &World, node: u32) -> UIElementId {
    let store = world.resource::<UIDocumentStore>();
    let (_, state) = store.iter().next().unwrap();
    state.identify(node)
}

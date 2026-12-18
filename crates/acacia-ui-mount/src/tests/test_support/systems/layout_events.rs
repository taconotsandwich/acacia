//! Layout events: an element that asks for them hears that its canvas was laid
//! out, and an element that did not ask hears nothing.

use super::*;
use crate::action_events::UIActionQueueExt;

/// `#outer` listens for layout and `#box`, inside it, for clicks alone.
/// `#box` grows while it carries `wide`.
pub const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#box { width: 10px; height: 10px; }
#box.wide { width: 40px; }
</style></head><body><div id="outer" acacia-on="layout"><div id="box" acacia-on="click"></div></div></body></html>"#;

/// Where each layout record the stream's current frame holds was delivered.
pub fn layout_records(world: &World) -> Vec<u32> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.event == UIEventId::Layout)
        .map(|record| {
            assert_eq!(record.event.phase, UIEventPhase::End, "layout publishes its end alone");
            record.node
        })
        .collect()
}

/// Run the style and layout passes of a new frame and answer where each
/// layout record it published was delivered.
pub fn laid_out(world: &mut World) -> Vec<u32> {
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_style_resolution_system(world);
    ui_layout_system(world);
    layout_records(world)
}

pub fn widen(world: &mut World, entity: acacia_core::Entity) {
    let boxed = node_index(world, entity, "#box");
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
        .live_node_mut(boxed)
        .expect("box node is live")
        .write_class("wide", true);
}

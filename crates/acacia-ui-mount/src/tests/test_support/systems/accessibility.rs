// What the platform is told a window means, and what it may ask back.
//
// These drive a real canvas through the ordinary frame and then read the
// exchange in acacia-window, the way a backend reads it. Nothing here reaches
// past that boundary: what a screen reader would be handed is what is asserted,
// and a request is made the way a backend makes one.

use acacia_window::{WindowAccessibility, WindowAccessibilityNode, WindowAccessibilityNodeId, WindowAccessibilityUpdate};

/// [`input_canvas_scaled`] on a world that also carries the platform exchange.
pub fn accessible_canvas(
    html: &str,
    width: u32,
    height: u32,
    scale_factor: f64,
) -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas_scaled(html, width, height, scale_factor);
    world.insert_resource(WindowAccessibility::default());
    (world, entity)
}

/// Run the passes that settle what a window means, in schedule order, and take
/// what the platform would be handed.
pub fn publish(world: &mut World) -> Option<WindowAccessibilityUpdate> {
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_semantics_system(world);
    ui_accessibility_publish_system(world);
    world
        .resource_mut::<WindowAccessibility>()
        .take_update(PRIMARY_WINDOW_ID)
}

/// The one node the platform was told about under `id`.
pub fn stated(
    update: &WindowAccessibilityUpdate,
    id: WindowAccessibilityNodeId,
) -> &WindowAccessibilityNode {
    update
        .changed
        .iter()
        .find(|node| node.id == id)
        .unwrap_or_else(|| panic!("the platform was never told about {id:?}"))
}

/// The platform's name for the element authored as `authored_id`.
pub fn platform_id(
    world: &World,
    entity: acacia_core::Entity,
    authored_id: &str,
) -> WindowAccessibilityNodeId {
    let store = world.resource::<UIDocumentStore>();
    let handle = store
        .get(entity)
        .and_then(|state| state.element_handle(world, authored_id))
        .unwrap_or_else(|| panic!("the document addresses {authored_id}"));
    crate::systems::accessibility::accessibility_node_id(&store, handle)
        .unwrap_or_else(|| panic!("the platform was never told about {authored_id} ({handle:?})"))
}

/// The platform's name for any published element handle.
pub fn platform_id_for(world: &World, handle: acacia_ui_api::UIElementId) -> WindowAccessibilityNodeId {
    let store = world.resource::<UIDocumentStore>();
    crate::systems::accessibility::accessibility_node_id(&store, handle)
        .unwrap_or_else(|| panic!("the platform was never told about {handle:?}"))
}

pub const CANVAS_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#greeting { width: 80px; height: 20px; }
</style></head><body>
<div id="greeting">Hello</div>
</body></html>"#;

/// The published size of a window's own node.
pub fn stated_root_size(update: &WindowAccessibilityUpdate) -> [f32; 2] {
    let root = update.root.expect("a published window has a root");
    let bounds = stated(update, root).bounds;
    [bounds[2], bounds[3]]
}

pub const PLATFORM_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#mute { width: 20px; height: 20px; }
#volume { width: 100px; height: 20px; }
#name { width: 100px; height: 20px; }
#go { width: 40px; height: 20px; }
#off { width: 40px; height: 20px; }
</style></head><body>
<input id="mute" type="checkbox" aria-label="mute">
<input id="volume" type="range" aria-label="volume" min="0" max="10" value="4">
<input id="name" aria-label="name">
<button id="go" aria-label="go" command="--start">Go</button>
<button id="off" aria-label="off" command="--stop" disabled="true">Off</button>
</body></html>"#;

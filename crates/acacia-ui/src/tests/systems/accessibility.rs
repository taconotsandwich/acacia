// What the platform is told a window means, and what it may ask back.
//
// These drive a real canvas through the ordinary frame and then read the
// exchange in acacia-window, the way a backend reads it. Nothing here reaches
// past that boundary: what a screen reader would be handed is what is asserted,
// and a request is made the way a backend makes one.

use acacia_window::{
    WindowAccessibility, WindowAccessibilityNode, WindowAccessibilityNodeId,
    WindowAccessibilityRole, WindowAccessibilityUpdate,
    };

/// [`input_canvas_scaled`] on a world that also carries the platform exchange.
pub(super) fn accessible_canvas(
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
pub(super) fn publish(world: &mut World) -> Option<WindowAccessibilityUpdate> {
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
pub(super) fn stated(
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
pub(super) fn platform_id(
    world: &World,
    entity: acacia_core::Entity,
    authored_id: &str,
) -> WindowAccessibilityNodeId {
    let handle = canvas(world, entity)
        .element_handle(authored_id)
        .unwrap_or_else(|| panic!("the document addresses {authored_id}"));
    WindowAccessibilityNodeId(handle.slot)
}

const CANVAS_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#greeting { width: 80px; height: 20px; }
</style></head><body>
<div id="greeting">Hello</div>
</body></html>"#;

#[test]
fn a_window_is_one_tree_with_its_canvases_under_it() {
    let (mut world, entity) = accessible_canvas(CANVAS_DOC, 200, 100, 1.0);
    let update = publish(&mut world).expect("a window carrying a canvas has something to say");

    // The window itself is the root a reader lands on, sized as the platform
    // measures it.
    let root = update.root.expect("a published window has a root");
    let window = stated(&update, root);
    assert_eq!(window.role, WindowAccessibilityRole::Window);
    assert_eq!(window.bounds, [0.0, 0.0, 200.0, 100.0]);

    // The canvas hangs under it, keeping the identity every other surface
    // addresses it by, and is a group rather than a second window.
    let canvas_root = canvas(&world, entity)
        .semantics()
        .root
        .expect("a mounted canvas has a semantic root");
    let canvas_id = WindowAccessibilityNodeId(canvas_root.slot);
    assert_eq!(window.children, vec![canvas_id]);
    assert_eq!(
        stated(&update, canvas_id).role,
        WindowAccessibilityRole::Group
    );

    // Everything the canvas means is in the same tree.
    let greeting = stated(&update, platform_id(&world, entity, "greeting"));
    assert_eq!(greeting.role, WindowAccessibilityRole::Label);
    assert_eq!(greeting.name.as_deref(), Some("Hello"));
}

#[test]
fn a_box_is_stated_in_the_pixels_the_platform_measures_in() {
    let (mut world, entity) = accessible_canvas(CANVAS_DOC, 400, 200, 2.0);
    let update = publish(&mut world).expect("a window carrying a canvas has something to say");

    // A canvas states its boxes in its own layout space. The platform is told
    // the same box in physical window pixels, which on a 2x display is twice
    // as far along and twice as big.
    let tree = canvas(&world, entity).semantics().clone();
    let greeting = named(&tree, "Hello");
    assert_eq!(greeting.bounds[2], 80.0, "80 logical pixels wide");

    let on_window = stated(&update, WindowAccessibilityNodeId(greeting.id.slot));
    assert_eq!(
        on_window.bounds,
        [
            greeting.bounds[0] * 2.0,
            greeting.bounds[1] * 2.0,
            160.0,
            40.0,
        ]
    );
    assert_eq!(
        stated_root_size(&update),
        [400.0, 200.0],
        "the window is stated in the same pixels"
    );
}

/// The published size of a window's own node.
fn stated_root_size(update: &WindowAccessibilityUpdate) -> [f32; 2] {
    let root = update.root.expect("a published window has a root");
    let bounds = stated(update, root).bounds;
    [bounds[2], bounds[3]]
}

pub(super) const PLATFORM_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#mute { width: 20px; height: 20px; }
#volume { width: 100px; height: 20px; }
#name { width: 100px; height: 20px; }
#go { width: 40px; height: 20px; }
#off { width: 40px; height: 20px; }
</style></head><body>
<toggle id="mute" accessibility-label="mute"></toggle>
<slider id="volume" accessibility-label="volume" min="0" max="10" value="4"></slider>
<input id="name" accessibility-label="name">
<button id="go" accessibility-label="go" data-action="start">Go</button>
<button id="off" accessibility-label="off" data-action="stop" disabled="true">Off</button>
</body></html>"#;

#[test]
fn only_what_a_node_offers_is_advertised_to_the_platform() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    let update = publish(&mut world).expect("the first frame states everything");

    let mute = stated(&update, platform_id(&world, entity, "mute")).actions;
    assert!(mute.invoke && !mute.set_value && !mute.set_text);
    assert!(
        !mute.focus,
        "keyboard focus never seats on a toggle, so it is not offered"
    );

    let volume = stated(&update, platform_id(&world, entity, "volume")).actions;
    assert!(volume.focus && volume.set_value && !volume.set_text);

    let name = stated(&update, platform_id(&world, entity, "name"));
    assert_eq!(name.role, WindowAccessibilityRole::TextInput);
    assert!(name.actions.set_text && !name.actions.set_value);

    let off = stated(&update, platform_id(&world, entity, "off"));
    assert!(off.disabled, "a disabled control says so");
    assert!(
        off.actions.is_empty(),
        "and offers nothing, because nothing would happen"
    );
}

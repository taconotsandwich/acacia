// What the platform is told a window means, and what it may ask back.
//
// These drive a real canvas through the ordinary frame and then read the
// exchange in acacia-window, the way a backend reads it. Nothing here reaches
// past that boundary: what a screen reader would be handed is what is asserted,
// and a request is made the way a backend makes one.

use acacia_window::{WindowAccessibilityNodeId, WindowAccessibilityRole};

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

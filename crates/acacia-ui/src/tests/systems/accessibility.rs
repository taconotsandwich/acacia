// What the platform is told a window means, and what it may ask back.
//
// These drive a real canvas through the ordinary frame and then read the
// exchange in acacia-window, the way a backend reads it. Nothing here reaches
// past that boundary: what a screen reader would be handed is what is asserted,
// and a request is made the way a backend makes one.

use acacia_window::{
    WindowAccessibility, WindowAccessibilityNode, WindowAccessibilityNodeId,
    WindowAccessibilityRequest, WindowAccessibilityRole, WindowAccessibilityUpdate,
    WindowAccessibilityValue,
};

/// [`input_canvas_scaled`] on a world that also carries the platform exchange.
fn accessible_canvas(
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
fn publish(world: &mut World) -> Option<WindowAccessibilityUpdate> {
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
fn stated(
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
fn platform_id(
    world: &World,
    entity: acacia_core::Entity,
    authored_id: &str,
) -> WindowAccessibilityNodeId {
    let handle = canvas(world, entity)
        .element_handle(authored_id)
        .unwrap_or_else(|| panic!("the document addresses {authored_id}"));
    WindowAccessibilityNodeId(handle.slot)
}

/// Ask of one node what a platform client asks, and run the pass that carries
/// it out.
fn ask(world: &mut World, target: WindowAccessibilityNodeId, request: WindowAccessibilityRequest) {
    world
        .resource_mut::<WindowAccessibility>()
        .request(PRIMARY_WINDOW_ID, target, request);
    ui_accessibility_action_system(world);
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
fn read_only_bindings_update_platform_state_and_refuse_accessibility_edits() {
    let (mut world, entity) = accessible_canvas(
        "<html><body><input id='field' value='node-id' data-bind-readonly='locked'></body></html>",
        200,
        100,
        1.0,
    );
    let id = platform_id(&world, entity, "field");
    for locked in [true, false] {
        {
            let store = world.resource_mut::<UiDocumentStore>();
            crate::set_presentation_binding(
                store.get_mut(entity).unwrap(),
                acacia_ui_api::UiBindingId::from_name("locked"),
                crate::UiBindingValue::Boolean(locked),
            )
            .unwrap();
        }
        let update = publish(&mut world).unwrap();
        let field = stated(&update, id);
        assert_eq!(field.read_only, locked);
        assert!(!field.disabled);
        assert!(field.actions.focus);
        assert_eq!(field.actions.set_text, !locked);
        ask(
            &mut world,
            id,
            WindowAccessibilityRequest::SetText("changed".into()),
        );
        let state = canvas(&world, entity);
        assert_eq!(
            crate::presentation_text(&state, state.element_handle("field").unwrap()).unwrap(),
            if locked { "node-id" } else { "changed" },
        );
    }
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

const PLATFORM_DOC: &str = r#"<html><head><style>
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
fn a_frame_that_settled_the_same_way_states_nothing_new() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    publish(&mut world).expect("the first frame states everything");
    assert!(
        publish(&mut world).is_none(),
        "a frame that changed nothing must not make the platform re-read a whole tree"
    );

    // One control changing is one node changing: the rest of the tree is
    // already what the platform holds.
    let mute = platform_id(&world, entity, "mute");
    ask(&mut world, mute, WindowAccessibilityRequest::Invoke);
    let update = publish(&mut world).expect("a flipped toggle is news");
    assert_eq!(
        update.changed.len(),
        1,
        "only the node whose facts changed is sent again"
    );
    assert_eq!(
        update.changed[0].value,
        WindowAccessibilityValue::Toggle(true)
    );
    assert!(update.removed.is_empty());
}

#[test]
fn what_the_platform_asks_is_what_an_ordinary_interaction_does() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    publish(&mut world).expect("the first frame states everything");
    let cursor = world.resource::<UiActionStream>().next_cursor();

    let name = platform_id(&world, entity, "name");
    let go = platform_id(&world, entity, "go");
    let volume = platform_id(&world, entity, "volume");
    ask(&mut world, name, WindowAccessibilityRequest::Focus);
    ask(&mut world, go, WindowAccessibilityRequest::Invoke);
    ask(
        &mut world,
        volume,
        WindowAccessibilityRequest::SetValue(7.0),
    );
    ask(
        &mut world,
        name,
        WindowAccessibilityRequest::SetText("Ada".to_owned()),
    );

    // Focus is seated where a click would have seated it.
    let input = node_index(&world, entity, "#name");
    assert_eq!(canvas(&world, entity).focused_node, Some(input));

    // The document is what the changes left, read back through the platform.
    let update = publish(&mut world).expect("four changes are news");
    assert_eq!(update.focus, Some(name), "the window names where focus is");
    assert_eq!(
        stated(&update, volume).value,
        WindowAccessibilityValue::Number {
            value: 7.0,
            min: 0.0,
            max: 10.0,
        }
    );
    assert_eq!(
        stated(&update, name).value,
        WindowAccessibilityValue::Text("Ada".to_owned())
    );

    // Every change published the action an ordinary interaction publishes, and
    // no action of its own.
    let published: Vec<_> = world
        .resource::<UiActionStream>()
        .iter()
        .filter(|record| record.event.sequence >= cursor)
        .map(|record| (record.event.what(), record.event.changed()))
        .collect();
    assert_eq!(
        published,
        vec![
            ((UiEventId::Focus, UiEventPhase::Start), None),
            ((UiEventId::Command, UiEventPhase::End), None),
            ((UiEventId::Change, UiEventPhase::End), Some(UiPropertyId::VALUE)),
            ((UiEventId::Change, UiEventPhase::End), Some(UiPropertyId::TEXT)),
        ]
    );
}

#[test]
fn a_client_may_only_act_on_what_it_was_told() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    publish(&mut world).expect("the first frame states everything");
    let cursor = world.resource::<UiActionStream>().next_cursor();

    // A node no canvas on this window ever published: a request naming it is
    // dropped rather than landing on whatever now sits at that slot.
    ask(
        &mut world,
        WindowAccessibilityNodeId(u64::MAX),
        WindowAccessibilityRequest::Invoke,
    );
    // A disabled control is inert to a screen reader for the same reason it is
    // inert to a pointer.
    let off = platform_id(&world, entity, "off");
    ask(&mut world, off, WindowAccessibilityRequest::Invoke);

    assert!(
        world
            .resource::<UiActionStream>()
            .iter()
            .all(|record| record.event.sequence < cursor),
        "neither request may reach the document"
    );
    assert!(
        publish(&mut world).is_none(),
        "and neither may change what the window means"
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

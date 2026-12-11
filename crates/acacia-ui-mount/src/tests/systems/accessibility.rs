// What the platform is told a window means, and what it may ask back.
//
// These drive a real canvas through the ordinary frame and then read the
// exchange in acacia-window, the way a backend reads it. Nothing here reaches
// past that boundary: what a screen reader would be handed is what is asserted,
// and a request is made the way a backend makes one.

use acacia_window::WindowAccessibilityRole;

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

    // The canvas hangs under it with a published opaque id distinct from the
    // window root, and is a group rather than a second window.
    let canvas_root = canvas(&world, entity)
        .semantics()
        .root
        .expect("a mounted canvas has a semantic root");
    let canvas_id = platform_id_for(&world, canvas_root);
    assert_ne!(canvas_id, root);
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

    let on_window = stated(&update, platform_id_for(&world, greeting.id));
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
fn recycled_collection_rows_issue_fresh_opaque_ids_and_retire_old_ones() {
    let markup = concat!(
        "<html><head><style>",
        "html, body { margin: 0; width: 300px; height: 200px; }",
        ".row { width: 200px; height: 24px; }",
        "</style><template name=\"row\">",
        "<button id=\"row\" class=\"row\" acacia-item-key=\"$key\" acacia-bind-text=\"$item.label\"></button>",
        "</template></head><body>",
        "<acacia-list-view id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></acacia-list-view>",
        "</body></html>",
    );
    let collection = acacia_ui_api::UiCollectionId::from_name("items");
    let label = acacia_ui_api::UiCollectionFieldId::from_name("label");
    let key = |id: i64| crate::mounted::UiSelectionKey::Integer(id);
    let make = |id: i64, text: &str| {
        crate::mounted::UiCollectionRecord::new(key(id), vec![(label, crate::UiBindingValue::text(text.to_owned()))])
    };

    let (mut world, entity) = accessible_canvas(markup, 300, 200, 1.0);
    crate::replace_presentation_collection(
        world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap(),
        collection,
        vec![make(1, "Alpha"), make(2, "Beta")],
    )
    .unwrap();
    let update = publish(&mut world).expect("first publish");
    let list_id = canvas(&world, entity).element_handle("list").unwrap();
    let old_beta = canvas(&world, entity)
        .collection_item_handle(list_id, &key(2), "row")
        .unwrap();
    let old_beta_platform = platform_id_for(&world, old_beta);
    assert_eq!(stated(&update, old_beta_platform).name.as_deref(), Some("Beta"));
    assert_eq!(
        crate::systems::accessibility::resolve_accessibility_node(
            &world.resource::<UiDocumentStore>(),
            old_beta_platform,
        ),
        Some((entity, old_beta))
    );

    // Park Beta's copy, then reuse that pooled slot for Gamma.
    crate::replace_presentation_collection(
        world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap(),
        collection,
        vec![make(1, "Alpha")],
    )
    .unwrap();
    publish(&mut world).expect("shrinking removes Beta");
    assert_eq!(
        crate::systems::accessibility::resolve_accessibility_node(
            &world.resource::<UiDocumentStore>(),
            old_beta_platform,
        ),
        None,
        "released row id must be retired"
    );

    crate::replace_presentation_collection(
        world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap(),
        collection,
        vec![make(1, "Alpha"), make(3, "Gamma")],
    )
    .unwrap();
    let recycled_update = publish(&mut world).expect("recycled row publishes");
    let gamma = canvas(&world, entity)
        .collection_item_handle(list_id, &key(3), "row")
        .unwrap();
    assert_eq!(gamma.slot, old_beta.slot, "Gamma reused Beta's pooled slot");
    assert_ne!(gamma.generation, old_beta.generation);
    let gamma_platform = platform_id_for(&world, gamma);
    assert_ne!(gamma_platform, old_beta_platform);
    assert_eq!(stated(&recycled_update, gamma_platform).name.as_deref(), Some("Gamma"));
    assert_eq!(
        crate::systems::accessibility::resolve_accessibility_node(
            &world.resource::<UiDocumentStore>(),
            gamma_platform,
        ),
        Some((entity, gamma))
    );
    assert_eq!(
        crate::systems::accessibility::resolve_accessibility_node(
            &world.resource::<UiDocumentStore>(),
            old_beta_platform,
        ),
        None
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



#[test]
fn css_load_system_drops_unresolvable_pending_key() {
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(AssetServer::new());

    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = build_test_state(&doc, None);
    state.pending_css_keys = vec!["missing/theme.css".to_string()];
    state.pending_css_keys.reserve(4);
    let capacity = state.pending_css_keys.capacity();
    world
        .get_resource_mut::<UIDocumentStore>()
        .unwrap()
        .insert(entity, state);

    ui_css_load_system(&mut world);

    let store = world.get_resource::<UIDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    assert!(
        state.pending_css_keys.is_empty(),
        "pending key should be drained even when it cannot be resolved"
    );
    assert_eq!(state.pending_css_keys.capacity(), capacity);
    assert!(
        state.css_handles.is_empty(),
        "no handle should be created for an unresolvable key"
    );
}

#[test]
fn css_restyle_system_appends_loaded_sheet_and_marks_dirty() {
    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    let css_id = acacia_core::AssetId::new();
    let handle = server.load_from_bytes::<CascadingStyleSheets>(css_id, b".x { color: red; }");
    assert_eq!(handle.state(), acacia_core::AssetState::Loaded);

    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());

    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = build_test_state(&doc, None);
    // Start with no dirty flags so the restyle dirtying is observable.
    state.for_each_live_node_mut(|mut node| {
        node.clear_dirty(DirtyFlags::all());
    });
    let inline_count = state.stylesheets.len();
    state.css_handles.push(handle);
    world
        .get_resource_mut::<UIDocumentStore>()
        .unwrap()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);

    let store = world.get_resource::<UIDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    assert_eq!(
        state.stylesheets.len(),
        inline_count + 1,
        "loaded external sheet should be appended after inline sheets"
    );
    assert_eq!(
        state.css_handles.len(),
        1,
        "loaded handle should remain bound for external stylesheet hot reload"
    );
    assert!(
        state
            .view()
            .live_node(state.root())
            .unwrap()
            .state()
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY),
        "root should be marked STYLE_DIRTY so styles re-resolve"
    );
}

#[test]
fn css_restyle_system_replaces_mounted_sheet_after_asset_reload() {
    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    let css_id = acacia_core::AssetId::new();
    let handle = server.load_from_bytes::<CascadingStyleSheets>(css_id, b".x { color: red; }");
    let reload_handle = handle.clone();

    let mut world = World::new();
    world.register_event::<acacia_loader::AssetEvent>();
    world.insert_resource(UIDocumentStore::new());
    let entity = world.spawn();
    let mut state = build_test_state(&empty_doc(Vec::new()), None);
    state.css_handles.push(handle);
    world
        .resource_mut::<UIDocumentStore>()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);
    let mounted_order = *world
        .resource::<UIDocumentStore>()
        .get(entity)
        .unwrap()
        .css_asset_orders
        .get(&css_id)
        .expect("loaded external stylesheet should have a mounted slot");
    let replacement = acacia_ui_style::parse_stylesheet(".x { color: blue; }").unwrap();
    assert!(reload_handle.reload_with(CascadingStyleSheets {
        stylesheet: replacement.clone(),
    }));
    world.send_event(acacia_loader::AssetEvent::Reloaded { id: css_id });
    world.swap_events();

    ui_css_restyle_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let inline = state.inline_stylesheets().count();
    assert_eq!(state.stylesheets.len(), inline + 1);
    assert_eq!(
        state.external_stylesheets[mounted_order],
        Some(replacement.clone())
    );
    assert_eq!(state.stylesheets[inline], replacement);
    assert!(
        state
            .view()
            .live_node(state.root())
            .unwrap()
            .state()
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY),
        "replacing an external sheet should restyle the mounted canvas"
    );
}

#[test]
fn css_restyle_system_unmounts_sheet_when_retained_asset_goes_missing() {
    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    let css_id = acacia_core::AssetId::new();
    let handle = server.load_from_bytes::<CascadingStyleSheets>(css_id, b".x { color: red; }");
    let removal_handle = handle.clone();

    let mut state = build_test_state(&empty_doc(Vec::new()), None);
    state.css_handles.push(handle);
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    let entity = world.spawn();
    world
        .resource_mut::<UIDocumentStore>()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);
    assert_eq!(
        world
            .resource::<UIDocumentStore>()
            .get(entity)
            .unwrap()
            .stylesheets
            .len(),
        2
    );
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .for_each_live_node_mut(|mut node| {
            node.clear_dirty(DirtyFlags::all());
        });

    assert!(removal_handle.set_missing());
    ui_css_restyle_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(state.stylesheets.len(), state.inline_stylesheets().count());
    assert!(state.external_stylesheets.iter().all(Option::is_none));
    assert!(state.css_handles.is_empty());
    assert!(
        state
            .view()
            .live_node(state.root())
            .unwrap()
            .state()
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY),
        "removing a mounted external sheet must restyle the canvas"
    );
}

#[test]
pub(super) fn external_stylesheets_mount_in_authored_order_when_second_loads_first() {
    crate::test_support::systems::external_stylesheets_mount_in_authored_order_when_second_loads_first();
}

/// A document whose `theme.css` link sits between two style blocks.
const LINK_BETWEEN_STYLES: &str = concat!(
    "<!DOCTYPE html><html><head>",
    "<style>.box { width: 10px; } @keyframes pulse { to { opacity: 0; } }</style>",
    "<link rel=\"stylesheet\" href=\"theme.css\">",
    "<style>.box { height: 30px; }</style>",
    "</head><body><div id=\"box\" class=\"box\"></div></body></html>"
);

/// A world with one canvas mounting `markup` as `ui/menu.html`, with `css`
/// loaded as its `ui/theme.css` and placed in the cascade.
fn linked_canvas(
    markup: &str,
    css: &[u8],
) -> (
    World,
    acacia_core::Entity,
    acacia_loader::Handle<CascadingStyleSheets>,
) {
    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    let handle = server.load_from_bytes::<CascadingStyleSheets>(acacia_core::AssetId::new(), css);
    let mut state = build_test_state(&crate::test_support::document(markup), Some("ui/menu.html"));
    assert_eq!(state.pending_css_keys, ["ui/theme.css"]);
    state.pending_css_keys.clear();
    state.css_asset_orders.insert(handle.id(), 0);
    state.css_handles.push(handle.clone());

    let mut world = World::new();
    world.register_event::<acacia_loader::AssetEvent>();
    world.insert_resource(server);
    world.insert_resource(UIDocumentStore::new());
    let entity = world.spawn();
    world
        .resource_mut::<UIDocumentStore>()
        .insert(entity, state);
    ui_css_restyle_system(&mut world);
    (world, entity, handle)
}

/// The width and height `#box` resolves to.
fn box_size(
    world: &mut World,
    entity: acacia_core::Entity,
) -> (
    acacia_ui_style::LengthPercentageAuto,
    acacia_ui_style::LengthPercentageAuto,
) {
    let state = world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap();
    resolve_styles_for_canvas(state, MediaEnvironment::default(), 0.0);
    let index = state.dom().query_selector("#box").expect("box");
    let style = state.style(index);
    (style.width, style.height)
}

#[test]
fn a_linked_sheet_cascades_at_its_link_among_the_inline_styles() {
    use acacia_ui_style::LengthPercentageAuto::Px;
    let (mut world, entity, _) = linked_canvas(
        LINK_BETWEEN_STYLES,
        b".box { width: 20px; height: 20px; } @keyframes pulse { to { opacity: 1; } }",
    );

    assert_eq!(
        box_size(&mut world, entity),
        (Px(20.0), Px(30.0)),
        "the linked sheet outranks the style above its link and yields to the one below it"
    );
    let store = world.resource::<UIDocumentStore>();
    let keyframes: Vec<usize> = store
        .get(entity)
        .unwrap()
        .stylesheets
        .iter()
        .map(|sheet| sheet.keyframes.len())
        .collect();
    assert_eq!(
        keyframes,
        [1, 1, 0],
        "the linked @keyframes follows the inline one of the same name, so it is the one an animation runs"
    );
}

#[test]
fn a_reloaded_linked_sheet_keeps_its_place_in_the_cascade() {
    use acacia_ui_style::LengthPercentageAuto::Px;
    let (mut world, entity, handle) = linked_canvas(LINK_BETWEEN_STYLES, b".box { width: 20px; height: 20px; }");
    assert_eq!(box_size(&mut world, entity), (Px(20.0), Px(30.0)));

    let replacement = acacia_ui_style::parse_stylesheet(".box { width: 25px; height: 25px; }").unwrap();
    assert!(handle.reload_with(CascadingStyleSheets {
        stylesheet: replacement.clone(),
    }));
    world.send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
    world.swap_events();
    ui_css_restyle_system(&mut world);

    assert_eq!(
        box_size(&mut world, entity),
        (Px(25.0), Px(30.0)),
        "the reloaded sheet still sits between the two style blocks"
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(state.stylesheets.len(), 3);
    assert_eq!(state.stylesheets[1], replacement);
}

#[test]
fn a_sheet_linked_twice_cascades_at_both_links() {
    use acacia_ui_style::LengthPercentageAuto::Px;
    let (mut world, entity, _) = linked_canvas(
        concat!(
            "<!DOCTYPE html><html><head>",
            "<link rel=\"stylesheet\" href=\"theme.css\">",
            "<style>.box { width: 10px; height: 10px; }</style>",
            "<link rel=\"stylesheet\" href=\"theme.css\">",
            "</head><body><div id=\"box\" class=\"box\"></div></body></html>"
        ),
        b".box { width: 20px; }",
    );

    assert_eq!(
        box_size(&mut world, entity),
        (Px(20.0), Px(10.0)),
        "the second link puts the sheet after the style block again"
    );
    let store = world.resource::<UIDocumentStore>();
    assert_eq!(store.get(entity).unwrap().stylesheet_link_slots, [Some(0), Some(0)]);
}

#[test]
fn a_restored_snapshot_keeps_each_linked_sheet_at_its_link() {
    let (mut world, entity, _) = linked_canvas(LINK_BETWEEN_STYLES, b".box { width: 20px; }");
    let state = world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap();
    let placed = state.stylesheets.clone();
    let bytes = crate::snapshot::capture(state).unwrap();
    crate::snapshot::restore(state, &bytes).unwrap();

    assert_eq!(state.stylesheets, placed);
}

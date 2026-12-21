

#[test]
fn css_load_system_drops_unresolvable_pending_key() {
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(AssetServer::new());

    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = crate::test_support::systems::build_test_state_on(&mut world, entity, &doc, None);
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
    let mut state = crate::test_support::systems::build_test_state_on(&mut world, entity, &doc, None);
    // Start with no dirty flags so the restyle dirtying is observable.
    let all: Vec<Entity> = UIWorldViews::new(&world).tree(&state).pre_order().collect();
    for node in all {
        state.clear_dirty(&mut world, node, DirtyFlags::all());
    }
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
        UIWorldViews::new(&world)
            .tree(state)
            .dirty(state.root())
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
    let mut state =
        crate::test_support::systems::build_test_state_on(&mut world, entity, &empty_doc(Vec::new()), None);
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
    assert!(acacia_loader::engine::handle_reload_with(
        &reload_handle,
        acacia_ui_core::engine::cascading_style_sheets(replacement.clone()),
    ));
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
        UIWorldViews::new(&world)
            .tree(state)
            .dirty(state.root())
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

    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    let entity = world.spawn();
    let mut state =
        crate::test_support::systems::build_test_state_on(&mut world, entity, &empty_doc(Vec::new()), None);
    state.css_handles.push(handle);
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
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let all: Vec<Entity> = UIWorldViews::new(world).tree(state).pre_order().collect();
        for node in all {
            state.clear_dirty(world, node, DirtyFlags::all());
        }
    });

    assert!(acacia_loader::engine::handle_set_missing(&removal_handle));
    ui_css_restyle_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(state.stylesheets.len(), state.inline_stylesheets().count());
    assert!(state.external_stylesheets.iter().all(Option::is_none));
    assert!(state.css_handles.is_empty());
    assert!(
        UIWorldViews::new(&world)
            .tree(state)
            .dirty(state.root())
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

    let mut world = World::new();
    world.register_event::<acacia_loader::AssetEvent>();
    world.insert_resource(server);
    world.insert_resource(UIDocumentStore::new());
    let entity = world.spawn();
    let mut state = crate::test_support::systems::build_test_state_on(
        &mut world,
        entity,
        &crate::test_support::document(markup),
        Some("ui/menu.html"),
    );
    assert_eq!(state.pending_css_keys, ["ui/theme.css"]);
    state.pending_css_keys.clear();
    state.css_asset_orders.insert(handle.id(), 0);
    state.css_handles.push(handle.clone());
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
    crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
        resolve_styles_for_canvas(world, state, MediaEnvironment::default(), 0.0);
        let index = state.query_selector(world, "#box").expect("box");
        let style = state.style(world, index);
        (style.width, style.height)
    })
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
    assert!(acacia_loader::engine::handle_reload_with(
        &handle,
        acacia_ui_core::engine::cascading_style_sheets(replacement.clone()),
    ));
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
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let placed = state.stylesheets.clone();
        let bytes = crate::snapshot::capture(world, state).unwrap();
        crate::snapshot::restore(world, state, &bytes).unwrap();

        assert_eq!(state.stylesheets, placed);
    });
}

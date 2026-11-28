

#[test]
fn css_load_system_drops_unresolvable_pending_key() {
    let mut world = World::new();
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(AssetServer::new());

    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = build_test_state(&doc, None);
    state.pending_css_keys = vec!["missing/theme.css".to_string()];
    state.pending_css_keys.reserve(4);
    let capacity = state.pending_css_keys.capacity();
    world
        .get_resource_mut::<UiDocumentStore>()
        .unwrap()
        .insert(entity, state);

    ui_css_load_system(&mut world);

    let store = world.get_resource::<UiDocumentStore>().unwrap();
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
    assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);

    let mut world = World::new();
    world.insert_resource(UiDocumentStore::new());

    let entity = world.spawn();
    let doc = empty_doc(Vec::new());
    let mut state = build_test_state(&doc, None);
    // Start with no dirty flags so the restyle dirtying is observable.
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    let inline_count = state.stylesheets.len();
    state.css_handles.push(handle);
    world
        .get_resource_mut::<UiDocumentStore>()
        .unwrap()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);

    let store = world.get_resource::<UiDocumentStore>().unwrap();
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
        state.nodes[state.root() as usize]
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
    world.insert_resource(UiDocumentStore::new());
    let entity = world.spawn();
    let mut state = build_test_state(&empty_doc(Vec::new()), None);
    state.css_handles.push(handle);
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);
    let mounted_order = *world
        .resource::<UiDocumentStore>()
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

    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(state.stylesheets.len(), state.inline_stylesheet_count + 1);
    assert_eq!(
        state.external_stylesheets[mounted_order],
        Some(replacement.clone())
    );
    assert_eq!(
        state.stylesheets[state.inline_stylesheet_count],
        replacement
    );
    assert!(
        state.nodes[state.root() as usize]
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
    world.insert_resource(UiDocumentStore::new());
    let entity = world.spawn();
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);
    assert_eq!(
        world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .stylesheets
            .len(),
        2
    );
    for node in &mut world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .nodes
    {
        node.dirty = DirtyFlags::empty();
    }

    assert!(removal_handle.set_missing());
    ui_css_restyle_system(&mut world);

    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(state.stylesheets.len(), state.inline_stylesheet_count);
    assert!(state.external_stylesheets.iter().all(Option::is_none));
    assert!(state.css_handles.is_empty());
    assert!(
        state.nodes[state.root() as usize]
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY),
        "removing a mounted external sheet must restyle the canvas"
    );
}

#[test]
pub(super) fn external_stylesheets_mount_in_authored_order_when_second_loads_first() {
    crate::test_support::systems::external_stylesheets_mount_in_authored_order_when_second_loads_first();
}

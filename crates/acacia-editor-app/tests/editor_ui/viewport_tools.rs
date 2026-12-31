use super::*;
use acacia_editor::state::{AssetEntry, ToolEntry};

fn has_tool(app: &App, entity: acacia_core::Entity, key: &str) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .element_handle(&app.world, "viewport-declared-tools")
        .is_some_and(|tools| {
            document
                .collection_item_handle(
                    &app.world,
                    tools,
                    &acacia_ui_mount::UISelectionKey::Text(key.into()),
                    "declared-tool",
                )
                .is_some()
        })
}

#[test]
fn declared_tools_follow_dimensions_and_component_selection() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    manifest(temp.path(), &[]);
    let mut state = EditorState::default();
    state.set_project("Tools", temp.path().to_string_lossy(), "Loaded");
    state.new_world("assets/worlds/main.acacia");
    state.clear_selection();
    let mut session = EditorSession::from_state(state);
    let declarations = serde_json::from_value(serde_json::json!({"tools": [
        {"id":"plane", "displayName":"Plane", "icon":"assets/icons/plane.png", "order":0, "dimensions":["2d"]},
        {"id":"space", "displayName":"Space", "icon":"assets/icons/space.png", "order":0, "dimensions":["3d"]},
        {"id":"health", "displayName":"Health", "icon":"assets/icons/health.png", "order":0, "dimensions":["3d"], "componentTarget":"test.Health"}
    ]})).unwrap();
    acacia_editor_host::managed_editor::apply_declared_tools(&mut session, &declarations, &|_| None);
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(
        acacia_api_desc::ComponentDescriptor::new(
            acacia_api_desc::DescriptorKey::new("test.Health").unwrap(),
            "Health",
            acacia_api_desc::ComponentDimension::Any,
        )
        .with_authoring(
            "Health",
            acacia_api_desc::ComponentCategory::Custom("test".into()),
            acacia_api_desc::ComponentClassification::authoring(),
        ),
    );
    session.set_component_manifest(manifest);
    let (mut app, thread, entity) = service_fixture_with(session);
    assert!(has_tool(&app, entity, "space"));
    assert!(!has_tool(&app, entity, "plane"));
    assert!(!has_tool(&app, entity, "health"));
    app.world.resource_mut::<EditorSurfaces>().viewport_view = (1, false);
    run_until_idle(&mut app);
    assert!(has_tool(&app, entity, "plane"));
    assert!(!has_tool(&app, entity, "space"));
    thread
        .handle()
        .with_session(|session| {
            assert!(session.create_node().is_success());
            let id = session.snapshot().selected_node_id;
            assert!(session.attach_component_to_node(&id, "Health").is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(has_tool(&app, entity, "space"));
    assert!(has_tool(&app, entity, "health"));
    assert!(!has_tool(&app, entity, "plane"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn declared_tools_follow_builtins_in_order_with_project_icons() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    manifest(temp.path(), &[]);
    std::fs::create_dir_all(temp.path().join("assets/icons")).unwrap();
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/assets/ui/icons/cursor-arrow-rays.png"),
        temp.path().join("assets/icons/paint.png"),
    )
    .unwrap();
    std::fs::copy(
        temp.path().join("assets/icons/paint.png"),
        temp.path().join("assets/icons/loose.png"),
    )
    .unwrap();
    let mut state = EditorState::default();
    state.set_project("Tools", temp.path().to_string_lossy(), "Loaded");
    state.new_world("assets/worlds/main.acacia");
    state.set_assets(vec![AssetEntry::new(
        "paint-icon",
        "Paint",
        "Image",
        "assets/icons/paint.png",
    )]);
    state.replace_declared_tools(vec![
        ToolEntry::declared("late", "Late", "assets/icons/loose.png", 50),
        ToolEntry::declared("early", "Early", "assets/icons/paint.png", -10),
    ]);
    let (mut app, thread, entity) = service_fixture_with(EditorSession::from_state(state));
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let tools = document
        .element_handle(&app.world, "viewport-declared-tools")
        .expect("declared tools have a toolbar collection");
    let button = |key: &str| {
        document
            .collection_item_handle(
                &app.world,
                tools,
                &acacia_ui_mount::UISelectionKey::Text(key.into()),
                "declared-tool",
            )
            .unwrap()
    };
    let rect = |handle| acacia_ui_mount::presentation_element_rect(&app.world, document, handle).unwrap();
    let rect_tool = rect(document.element_handle(&app.world, "viewport-tool-rect").unwrap());
    let early = rect(button("early"));
    let late = rect(button("late"));
    assert!(rect_tool.x < early.x && early.x < late.x);
    assert_eq!(early.width.get(), 20.0);
    let containers = [button("early"), button("late")];
    drop(store);
    {
        let targets = &app
            .world
            .resource::<acacia_editor_ui::thumbnails::EditorThumbnails>()
            .targets;
        assert_eq!(
            targets
                .iter()
                .filter(|target| containers.contains(&target.container))
                .count(),
            2
        );
        assert!(
            targets
                .iter()
                .any(|target| target.asset == "paint-icon" && target.container == containers[0])
        );
        assert!(
            targets
                .iter()
                .any(|target| target.asset == "assets/icons/loose.png" && target.container == containers[1])
        );
        assert!(
            targets
                .iter()
                .all(|target| target.project == temp.path().to_string_lossy())
        );
    }
    let point = hierarchy::center(&app, entity, containers[0]);
    click_at(&mut app, point);
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(snapshot.active_tool.as_str(), "select");
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("early") && entry.message.contains("could not activate"))
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn engine_tool_uses_a_shipped_icon_without_a_project_thumbnail() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    manifest(temp.path(), &[]);
    let mut state = EditorState::default();
    state.set_project("Tools", temp.path().to_string_lossy(), "Loaded");
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    let declarations = serde_json::from_str(
        r#"{"tools":[{"id":"acacia.shape","displayName":"Shape","icon":"builtin:shape-edit","order":0,"engine":true}]}"#,
    ).unwrap();
    acacia_editor_host::managed_editor::apply_declared_tools(&mut session, &declarations, &|_| None);
    let (mut app, thread, entity) = service_fixture_with(session);
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let tools = document.element_handle(&app.world, "viewport-declared-tools").unwrap();
    let item = |local: &str| {
        document
            .collection_item_handle(
                &app.world,
                tools,
                &acacia_ui_mount::UISelectionKey::Text("acacia.shape".into()),
                local,
            )
            .unwrap()
    };
    let icon = item("declared-tool-builtin-icon");
    let image = item("declared-tool-icon");
    assert!(!document.is_hidden_at(&app.world, document.resolve(&app.world, icon).unwrap()));
    assert!(document.is_hidden_at(&app.world, document.resolve(&app.world, image).unwrap()));
    let button = item("declared-tool");
    drop(store);
    component_icons::assert_icon(&app, entity, icon, "shape-edit", 16.0);
    assert!(
        app.world
            .resource::<acacia_editor_ui::thumbnails::EditorThumbnails>()
            .targets
            .iter()
            .all(|target| target.container != button)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn terrain_sculpt_tool_uses_shipped_terrain_sculpt_icon() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    manifest(temp.path(), &[]);
    let mut state = EditorState::default();
    state.set_project("Tools", temp.path().to_string_lossy(), "Loaded");
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    let declarations = serde_json::from_str(
        r#"{"tools":[{"id":"acacia.terrain3d.sculpt","displayName":"Sculpt Terrain",
            "icon":"builtin:terrain-sculpt","order":0,"dimensions":["3d"],"engine":true}]}"#,
    )
    .unwrap();
    acacia_editor_host::managed_editor::apply_declared_tools(&mut session, &declarations, &|_| None);
    let (mut app, thread, entity) = service_fixture_with(session);
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let tools = document.element_handle(&app.world, "viewport-declared-tools").unwrap();
    let item = |local: &str| {
        document
            .collection_item_handle(
                &app.world,
                tools,
                &acacia_ui_mount::UISelectionKey::Text("acacia.terrain3d.sculpt".into()),
                local,
            )
            .unwrap()
    };
    let icon = item("declared-tool-builtin-icon");
    let image = item("declared-tool-icon");
    assert!(!document.is_hidden_at(&app.world, document.resolve(&app.world, icon).unwrap()));
    assert!(document.is_hidden_at(&app.world, document.resolve(&app.world, image).unwrap()));
    let button = item("declared-tool");
    drop(store);
    component_icons::assert_icon(&app, entity, icon, "terrain-sculpt", 16.0);
    assert!(
        app.world
            .resource::<acacia_editor_ui::thumbnails::EditorThumbnails>()
            .targets
            .iter()
            .all(|target| target.container != button)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

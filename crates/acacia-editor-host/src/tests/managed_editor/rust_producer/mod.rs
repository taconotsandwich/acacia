use super::*;

#[test]
fn the_linked_rust_plugin_declares_one_of_each_kind() {
    let document = rust_fixture::declarations();

    assert_eq!(document.windows.len(), 1);
    assert_eq!(document.commands.len(), 1);
    assert_eq!(document.menu_items.len(), 1);
    assert_eq!(document.shortcuts.len(), 1);
    assert_eq!(document.node_creations.len(), 1);
    assert_eq!(document.tools.len(), 1);
    assert_eq!(document.asset_actions.len(), 1);
    assert_eq!(document.asset_preview_providers.len(), 1);
    assert_eq!(document.overlays.len(), 1);
    assert_eq!(document.component_editors.len(), 1);
    assert_eq!(document.field_drawers.len(), 1);
    assert_eq!(document.build_processors.len(), 1);
    assert_eq!(document.asset_postprocessors.len(), 1);
    assert_eq!(document.hooks.len(), 1);
    assert_eq!(document.settings_pages.len(), 1);
    assert_eq!(document.graph_schemas.len(), 1);
    assert_eq!(document.graph_live_adapters.len(), 1);
    assert_eq!(document.graph_node_preview_providers.len(), 1);
    assert_eq!(
        document.graph_live_adapters[0].domain,
        "acacia.editor_host_fixture.graph"
    );
    assert_eq!(
        document.graph_node_preview_providers[0].domain,
        "acacia.editor_host_fixture.graph"
    );
    assert_eq!(
        document.loaded_plugin_assemblies,
        vec!["acacia_editor_host_fixture".to_string()]
    );

    let window = document.windows.first().unwrap();
    assert_eq!(window.id, "fixture.window.notes");
    assert_eq!(window.default_dock_area, "Right");

    let command = document.commands.first().unwrap();
    assert_eq!(command.id, "fixture.command.clear");
    assert_eq!(command.display_name, "Clear Fixture Notes");

    let menu_item = document.menu_items.first().unwrap();
    assert_eq!(menu_item.path, "Fixture/Clear Notes");
    assert_eq!(menu_item.order, 10);

    let shortcut = document.shortcuts.first().unwrap();
    assert_eq!(shortcut.command_id, "fixture.command.clear");
    assert_eq!(shortcut.shortcut, "Ctrl+Shift+K");

    let creation = document.node_creations.first().unwrap();
    assert_eq!(
        acacia_node::engine::node_dimension_from_serialized_key(&creation.dimension),
        Some(acacia_editor::state::NodeDimension::D2)
    );
    assert_eq!(creation.menu_title(), "Fixture Sprite");
    assert_eq!(creation.component_names(), vec!["FixtureSprite"]);

    let tool = document.tools.first().unwrap();
    assert_eq!(tool.icon, "assets/icons/fixture-move.png");
    assert_eq!(tool.dimensions, vec!["2d".to_string()]);

    let action = document.asset_actions.first().unwrap();
    assert_eq!(action.extensions, vec![".png".to_string()]);

    let provider = document.asset_preview_providers.first().unwrap();
    assert_eq!(provider.id, "fixture.preview.png");
    assert_eq!(provider.data_types, vec!["FixtureData".to_string()]);

    let overlay = document.overlays.first().unwrap();
    assert_eq!(overlay.title, "Fixture Stats");
    assert!(overlay.default_display);

    let editor = document.component_editors.first().unwrap();
    assert_eq!(
        editor.component_type,
        "script://GameAssembly/Acacia.Engine.Cameras2D.CameraFollow2D"
    );
    assert_eq!(editor.editor_type, "AcaciaEditorHostFixture.FixtureCameraFollowEditor");

    let processor = document.build_processors.first().unwrap();
    assert_eq!(processor.type_name, "Fixture.Build.StripDebugSymbols");
    assert_eq!(
        document.asset_postprocessors[0].type_name,
        "Fixture.Assets.GenerateThumbnails"
    );

    let hook = document.hooks.first().unwrap();
    assert_eq!(hook.kind, "codeInitializing");
    assert_eq!(hook.method, "Initialize");

    let page = document.settings_pages.first().unwrap();
    assert_eq!(page.path, "Project/Fixture");
    assert_eq!(page.scope, "user");
    assert_eq!(page.keywords, vec!["fixture".to_string(), "notes".to_string()]);
}

#[test]
fn the_emitted_document_round_trips_through_the_shared_decode_path() {
    assert_eq!(
        parse_declarations(&rust_fixture::document_json()).unwrap(),
        rust_fixture::declarations()
    );
}

#[test]
fn the_emitted_document_carries_the_managed_field_names() {
    let json = rust_fixture::document_json();

    for key in [
        "windows",
        "commands",
        "menuItems",
        "shortcuts",
        "nodeCreations",
        "tools",
        "assetActions",
        "assetPreviewProviders",
        "overlays",
        "componentEditors",
        "fieldDrawers",
        "buildProcessors",
        "assetPostprocessors",
        "hooks",
        "settingsPages",
        "graphSchemas",
        "graphLiveAdapters",
        "graphNodePreviewProviders",
        "loadedPluginAssemblies",
    ] {
        let field = format!("\"{key}\":");
        assert!(json.contains(&field), "the emitted document must carry `{key}`: {json}");
    }

    assert!(json.contains("\"defaultDockArea\":\"Right\""));
    assert!(json.contains("\"stableId\":\"FixtureSprite\""));
    assert!(json.contains("\"typeName\":\"Fixture.Build.StripDebugSymbols\""));
}

#[test]
fn the_emitted_document_is_byte_stable_across_calls() {
    assert_eq!(rust_fixture::document_json(), rust_fixture::document_json());
}

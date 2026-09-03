use super::*;

/// The fixture Rust plugin: one declaration of each of the eleven kinds,
/// contributed the way a project's plugin crate contributes them - `'static`
/// data appended to the distributed slice, compiled into this binary. The two
/// linkme attributes are the pair the `#[script]` expansion emits: the second
/// points linkme's generated code at this crate's re-export, so a plugin needs
/// no dependency on linkme itself.
///
/// Every literal here is one the managed producer can declare too: icon ids come
/// from the editor's Heroicons set, asset extensions carry the leading dot the
/// managed registries require, and the tool and overlay mode are the names of
/// the C# enum members those fields are rendered from. That is what lets
/// `super::declaration_differential` declare the same plugin in C# and compare
/// the two documents byte for byte; a value only one producer can express would
/// make that comparison impossible rather than merely different.
const FIXTURE_PLUGIN: &str = "acacia_editor_host_fixture";

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_WINDOW: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Window(EditorWindow {
        id: "fixture.window.notes",
        title: "Fixture Notes",
        category: "Fixture",
        default_dock_area: "Right",
    }),
};

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_COMMAND: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Command(EditorCommand {
        id: "fixture.command.clear",
        display_name: "Clear Fixture Notes",
        category: "Fixture",
        description: "Clear the fixture notes window",
    }),
};

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_MENU_ITEM: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::MenuItem(EditorMenuItem {
        path: "Fixture/Clear Notes",
        command_id: "fixture.command.clear",
        order: 10,
    }),
};

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_SHORTCUT: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Shortcut(EditorShortcut {
        command_id: "fixture.command.clear",
        shortcut: "Ctrl+Shift+K",
    }),
};

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_NODE_CREATION: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::NodeCreation(EditorNodeCreation {
        id: "fixture.create.sprite",
        menu_path: "Create/Fixture Sprite",
        display_name: "Fixture Sprite",
        dimension: "2d",
        components: &[EditorComponentType {
            stable_id: "FixtureSprite",
            display_name: "Fixture Sprite",
        }],
        icon_id: "photo",
        order: 20,
        placement: "none",
    }),
};

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_TOOL: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Tool(EditorTool {
        id: "fixture.tool.move",
        display_name: "Fixture Move",
        tool: "Move",
        dimensions: &["2d"],
        icon_id: "move",
        order: 30,
    }),
};

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_ASSET_ACTION: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::AssetAction(EditorAssetAction {
        id: "fixture.asset.reimport",
        menu_path: "Fixture/Reimport",
        display_name: "Reimport",
        extensions: &[".png"],
        icon_id: "reimport",
        order: 40,
    }),
};

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_ASSET_PREVIEW_PROVIDER: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::AssetPreviewProvider(EditorAssetPreviewProvider {
        id: "fixture.preview.png",
        display_name: "Fixture Preview",
        extensions: &[".png"],
        order: 50,
    }),
};

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_OVERLAY: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Overlay(EditorOverlay {
        id: "fixture.overlay.stats",
        title: "Fixture Stats",
        mode: "World",
        order: 60,
    }),
};

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_INSPECTOR_EDITOR: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::InspectorEditor(EditorInspectorEditor {
        id: "fixture.inspector.sprite",
        component_type: EditorComponentType {
            stable_id: "FixtureSprite",
            display_name: "Fixture Sprite",
        },
        display_name: "Fixture Sprite Inspector",
        priority: 70,
    }),
};

#[::acacia_script_rs::editor::linkme::distributed_slice(
    ::acacia_script_rs::editor::EDITOR_DECLARATIONS
)]
#[linkme(crate = ::acacia_script_rs::editor::linkme)]
static FIXTURE_BUILD_PROCESSOR: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::BuildProcessor(EditorBuildProcessor {
        type_name: "Fixture.Build.StripDebugSymbols",
    }),
};

/// A window declaration under a chosen plugin and id, for the ordering tests.
fn window_entry(plugin: &'static str, id: &'static str) -> EditorDeclaration {
    EditorDeclaration {
        plugin,
        kind: EditorDeclarationKind::Window(EditorWindow {
            id,
            title: "Window",
            category: "Fixture",
            default_dock_area: "Left",
        }),
    }
}

#[test]
fn the_linked_rust_plugin_declares_one_of_each_kind() {
    let producer: &dyn DeclarationProducer = &LinkedRustDeclarationProducer;
    let document = producer.startup_declarations(None).unwrap();

    assert_eq!(document.windows.len(), 1);
    assert_eq!(document.commands.len(), 1);
    assert_eq!(document.menu_items.len(), 1);
    assert_eq!(document.shortcuts.len(), 1);
    assert_eq!(document.node_creations.len(), 1);
    assert_eq!(document.tools.len(), 1);
    assert_eq!(document.asset_actions.len(), 1);
    assert_eq!(document.asset_preview_providers.len(), 1);
    assert_eq!(document.overlays.len(), 1);
    assert_eq!(document.inspector_editors.len(), 1);
    assert_eq!(document.build_processors.len(), 1);
    assert_eq!(
        document.loaded_plugin_assemblies,
        vec![FIXTURE_PLUGIN.to_string()]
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
        creation.dimension_kind(),
        Some(acacia_editor::state::NodeDimension::D2)
    );
    assert_eq!(creation.menu_title(), "Fixture Sprite");
    assert_eq!(creation.component_names(), vec!["FixtureSprite"]);

    let tool = document.tools.first().unwrap();
    assert_eq!(tool.tool, "Move");
    assert_eq!(tool.dimensions, vec!["2d".to_string()]);

    let action = document.asset_actions.first().unwrap();
    assert_eq!(action.extensions, vec![".png".to_string()]);

    let provider = document.asset_preview_providers.first().unwrap();
    assert_eq!(provider.id, "fixture.preview.png");

    let overlay = document.overlays.first().unwrap();
    assert_eq!(overlay.mode, "World");

    let inspector = document.inspector_editors.first().unwrap();
    assert_eq!(inspector.component_type.stable_id, "FixtureSprite");
    assert_eq!(inspector.priority, 70);

    let processor = document.build_processors.first().unwrap();
    assert_eq!(processor.type_name, "Fixture.Build.StripDebugSymbols");
}

#[test]
fn the_emitted_document_round_trips_through_the_shared_decode_path() {
    let producer = LinkedRustDeclarationProducer;
    let json = producer.startup_declarations_json().unwrap();

    assert_eq!(
        parse_declarations(&json).unwrap(),
        producer.startup_declarations(None).unwrap()
    );
}

#[test]
fn the_emitted_document_carries_the_managed_field_names() {
    let json = LinkedRustDeclarationProducer
        .startup_declarations_json()
        .unwrap();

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
        "inspectorEditors",
        "buildProcessors",
        "loadedPluginAssemblies",
    ] {
        let field = format!("\"{key}\":");
        assert!(
            json.contains(&field),
            "the emitted document must carry `{key}`: {json}"
        );
    }

    assert!(json.contains("\"defaultDockArea\":\"Right\""));
    assert!(json.contains("\"stableId\":\"FixtureSprite\""));
    assert!(json.contains("\"typeName\":\"Fixture.Build.StripDebugSymbols\""));
}

#[test]
fn the_emitted_document_is_byte_stable_across_calls() {
    let producer = LinkedRustDeclarationProducer;

    assert_eq!(
        producer.startup_declarations_json().unwrap(),
        producer.startup_declarations_json().unwrap()
    );
}

#[test]
fn link_order_cannot_change_the_emitted_document() {
    let forward = [
        window_entry("beta_plugin", "fixture.order.b"),
        window_entry("alpha_plugin", "fixture.order.a"),
    ];
    let mut reversed = forward;
    reversed.reverse();

    assert_eq!(
        declarations_json(&forward).unwrap(),
        declarations_json(&reversed).unwrap()
    );

    let document = declarations_from(&forward);
    let ids: Vec<&str> = document
        .windows
        .iter()
        .map(|window| window.id.as_str())
        .collect();
    assert_eq!(ids, ["fixture.order.a", "fixture.order.b"]);
    assert_eq!(
        document.loaded_plugin_assemblies,
        vec!["alpha_plugin".to_string(), "beta_plugin".to_string()]
    );
}

#[test]
fn the_extra_plugin_assembly_is_accepted_and_ignored() {
    let producer = LinkedRustDeclarationProducer;

    assert_eq!(
        producer
            .startup_declarations(Some(Path::new("/nonexistent/Project.Scripts.dll")))
            .unwrap(),
        producer.startup_declarations(None).unwrap()
    );
}

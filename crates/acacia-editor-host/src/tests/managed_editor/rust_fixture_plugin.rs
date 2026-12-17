use acacia_script_rs::__private::*;

/// The fixture Rust plugin: one declaration of each kind,
/// contributed the way a project's plugin crate contributes them - `'static`
/// data appended to the distributed slice, compiled into this binary. The two
/// linkme attributes are the pair the `#[script]` expansion emits: the second
/// points linkme's generated code at this crate's re-export, so a plugin needs
/// no dependency on linkme itself.
///
/// Every literal here is one the managed producer can declare too: icon ids come
/// from the editor's Heroicons set, asset extensions carry the leading dot the
/// managed registries require, and the tool is the name of the C# enum member
/// that field is rendered from. That is what lets
/// `super::declaration_differential` declare the same plugin in C# and compare
/// the two documents byte for byte; a value only one producer can express would
/// make that comparison impossible rather than merely different.
pub const FIXTURE_PLUGIN: &str = "acacia_editor_host_fixture";

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_FIELD_DRAWER: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::FieldDrawer(EditorFieldDrawer {
        attribute: "script://GameAssembly/AcaciaEditorHostFixture.FixtureRangeAttribute",
        drawer_type: "AcaciaEditorHostFixture.FixtureFieldDrawer",
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_WINDOW: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Window(EditorWindowDescriptor {
        id: "fixture.window.notes",
        title: "Fixture Notes",
        category: "Fixture",
        default_dock_area: "Right",
        instances: acacia_script_manifest::editor::EditorWindowInstances::Single,
        opens: &[],
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_COMMAND: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Command(EditorCommand {
        id: "fixture.command.clear",
        display_name: "Clear Fixture Notes",
        category: "Fixture",
        description: "Clear the fixture notes window",
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_MENU_ITEM: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::MenuItem(EditorMenuItem {
        path: "Fixture/Clear Notes",
        command_id: "fixture.command.clear",
        order: 10,
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_SHORTCUT: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Shortcut(EditorShortcut {
        command_id: "fixture.command.clear",
        shortcut: "Ctrl+Shift+K",
        context: None,
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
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
        command_id: None,
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_TOOL: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Tool(EditorToolDescriptor {
        id: "fixture.tool.move",
        display_name: "Fixture Move",
        dimensions: &["2d"],
        icon: "assets/icons/fixture-move.png",
        order: 30,
        component_target: None,
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_ASSET_ACTION: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::AssetAction(EditorAssetAction {
        id: "fixture.asset.reimport",
        menu_path: "Fixture/Reimport",
        display_name: "Reimport",
        extensions: &[".png"],
        icon_id: "reimport",
        order: 40,
        command_id: None,
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_ASSET_PREVIEW_PROVIDER: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::AssetPreviewProvider(EditorAssetPreviewProvider {
        id: "fixture.preview.png",
        display_name: "Fixture Preview",
        extensions: &[".png"],
        data_types: &["FixtureData"],
        order: 50,
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_OVERLAY: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Overlay(EditorOverlayDescriptor {
        id: "fixture.overlay.stats",
        title: "Fixture Stats",
        default_display: true,
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_COMPONENT_EDITOR: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::ComponentEditor(EditorComponentEditor {
        component_type: "script://GameAssembly/Acacia.Engine.Cameras2D.CameraFollow2D",
        editor_type: "AcaciaEditorHostFixture.FixtureCameraFollowEditor",
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_BUILD_PROCESSOR: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::BuildProcessor(EditorBuildProcessor {
        type_name: "Fixture.Build.StripDebugSymbols",
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_ASSET_POSTPROCESSOR: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::AssetPostprocessor(EditorAssetPostprocessor {
        type_name: "Fixture.Assets.GenerateThumbnails",
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_HOOK: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::Hook(EditorHook {
        kind: "codeInitializing",
        type_name: "AcaciaEditorHostFixture.FixtureHooks",
        method: "Initialize",
        order: 0,
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_GIZMO: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::GizmoDrawer(EditorGizmoDrawer {
        component: "AcaciaEditorHostFixture.FixtureTurret",
        type_name: "AcaciaEditorHostFixture.FixtureHooks",
        method: "DrawRange",
        selected: true,
        not_selected: true,
    }),
};

#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_SETTINGS_PAGE: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::SettingsPage(EditorSettingsPage {
        path: "Project/Fixture",
        scope: "user",
        keywords: &["fixture", "notes"],
    }),
};

/// The one kind only a Rust plugin declares: the managed editor has no graph
/// schemas, so the differential compares the documents without it.
#[::acacia_script_rs::__private::linkme::distributed_slice(::acacia_script_rs::__private::EDITOR_DECLARATIONS)]
#[linkme(crate = ::acacia_script_rs::__private::linkme)]
static FIXTURE_GRAPH_SCHEMA: EditorDeclaration = EditorDeclaration {
    plugin: FIXTURE_PLUGIN,
    kind: EditorDeclarationKind::GraphSchema(EditorGraphSchema {
        domain: "acacia.editor_host_fixture.graph",
    }),
};

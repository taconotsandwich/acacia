use super::*;
use declarations::{parse_declarations, validate_declarations};

mod contract_snapshot;
mod declaration_differential;
mod project_reload;
mod rust_fixture;
mod rust_producer;

#[test]
fn parses_managed_node_declarations() {
    let json = r#"{
            "windows": [],
            "commands": [],
            "menuItems": [],
            "shortcuts": [],
            "nodeCreations": [{
                "id": "acacia.create.camera2d",
                "menuPath": "Create/Camera2D",
                "displayName": "Camera2D",
                "dimension": "2d",
                "components": [{ "stableId": "Camera2D", "displayName": "Camera2D" }],
                "iconId": "photo",
                "order": 30,
                "placement": "none"
            }],
            "tools": [],
            "assetActions": [],
            "assetPreviewProviders": [],
            "overlays": [],
            "inspectorEditors": [],
            "loadedPluginAssemblies": ["Acacia.Editor"]
        }"#;

    let declarations: ManagedEditorDeclarations = serde_json::from_str(json).unwrap();
    validate_declarations(&declarations).unwrap();
    let creation = declarations.node_creations.first().unwrap();
    assert_eq!(
        acacia_editor::state::NodeDimension::from_serialized_key(&creation.dimension),
        Some(acacia_editor::state::NodeDimension::D2)
    );
    assert_eq!(creation.menu_title(), "Camera2D");
    assert_eq!(creation.component_names(), vec!["Camera2D"]);
}

#[test]
fn rejects_unknown_node_dimension() {
    let declarations = ManagedEditorDeclarations {
        windows: Vec::new(),
        commands: Vec::new(),
        menu_items: Vec::new(),
        shortcuts: Vec::new(),
        node_creations: vec![NodeCreationDeclaration {
            id: "bad".to_string(),
            menu_path: "Create/Bad".to_string(),
            display_name: "Bad".to_string(),
            dimension: "ui".to_string(),
            components: Vec::new(),
            icon_id: "document".to_string(),
            order: 0,
            placement: "none".to_string(),
        }],
        tools: Vec::new(),
        asset_actions: Vec::new(),
        asset_preview_providers: Vec::new(),
        overlays: Vec::new(),
        inspector_editors: Vec::new(),
        build_processors: Vec::new(),
        loaded_plugin_assemblies: Vec::new(),
    };

    assert!(matches!(
        validate_declarations(&declarations),
        Err(acacia_script_manifest::editor::DeclarationError::UnsupportedDimension { .. })
    ));
}

#[test]
fn declarations_and_bootstrap_are_split_from_managed_editor_root() {
    let root_src = include_str!("../../managed_editor.rs");
    let declarations_src = include_str!("../../../../acacia-script-manifest/src/editor.rs");
    let bootstrap_src = include_str!("../../managed_editor/bootstrap.rs");

    assert!(
        root_src.contains("#[path = \"managed_editor/declarations.rs\"]\nmod declarations;"),
        "managed editor root must load declarations through a focused module"
    );
    assert!(
        root_src.contains("#[path = \"managed_editor/bootstrap.rs\"]\nmod bootstrap;"),
        "managed editor root must load FFI bootstrap through a focused module"
    );

    for name in [
        "EditorWindowDeclaration",
        "CommandDeclaration",
        "MenuItemDeclaration",
        "ShortcutDeclaration",
        "NodeCreationDeclaration",
        "ComponentTypeDeclaration",
        "EditorToolDeclaration",
        "AssetActionDeclaration",
        "AssetPreviewProviderDeclaration",
        "ManagedTypeDeclaration",
        "EditorOverlayDeclaration",
        "InspectorEditorDeclaration",
        "ManagedEditorDeclarations",
    ] {
        let declaration = format!("{}{}", "pub struct ", name);
        assert!(
            !root_src.contains(&declaration),
            "managed editor root must not own declaration struct `{declaration}`"
        );
        assert!(
            declarations_src.contains(&declaration),
            "declarations module must own `{declaration}`"
        );
    }

    for (prefix, name) in [
        ("fn ", "load_startup_declarations("),
        ("fn ", "resolve_callback<T>("),
    ] {
        let helper = format!("{prefix}{name}");
        assert!(
            !root_src.contains(&helper),
            "managed editor root must not own FFI bootstrap helper `{helper}`"
        );
        assert!(
            bootstrap_src.contains(&helper),
            "bootstrap module must own helper `{helper}`"
        );
    }
}

const PRODUCER_FIXTURE_JSON: &str = r#"{
        "windows": [{
            "id": "acacia.window.notes",
            "title": "Notes",
            "category": "General",
            "defaultDockArea": "Right"
        }],
        "commands": [{
            "id": "acacia.command.notes.clear",
            "displayName": "Clear Notes",
            "category": "General",
            "description": "Clear the notes window"
        }],
        "menuItems": [{
            "path": "Managed/Clear Notes",
            "commandId": "acacia.command.notes.clear",
            "order": 10
        }],
        "shortcuts": [],
        "nodeCreations": [{
            "id": "acacia.create.sprite2d",
            "menuPath": "Create/Sprite2D",
            "displayName": "Sprite2D",
            "dimension": "2d",
            "components": [{ "stableId": "Sprite2D", "displayName": "Sprite2D" }],
            "iconId": "photo",
            "order": 20,
            "placement": "none"
        }],
        "tools": [],
        "assetActions": [],
        "assetPreviewProviders": [],
        "overlays": [],
        "inspectorEditors": [],
        "loadedPluginAssemblies": ["Acacia.Editor"]
    }"#;

struct FixedJsonProducer(&'static str);

impl DeclarationProducer for FixedJsonProducer {
    fn startup_declarations(
        &self,
        _extra_plugin_assembly: Option<&Path>,
    ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
        Ok(parse_declarations(self.0)?)
    }
}

#[test]
fn a_producer_yields_the_same_declarations_as_the_direct_parse() {
    let producer: &dyn DeclarationProducer = &FixedJsonProducer(PRODUCER_FIXTURE_JSON);

    let produced = producer.startup_declarations(None).unwrap();
    let parsed_directly = parse_declarations(PRODUCER_FIXTURE_JSON).unwrap();

    assert_eq!(produced, parsed_directly);
    assert_eq!(produced.windows.len(), 1);
    assert_eq!(produced.commands.len(), 1);
    assert_eq!(
        acacia_editor::state::NodeDimension::from_serialized_key(
            &produced.node_creations.first().unwrap().dimension
        ),
        Some(acacia_editor::state::NodeDimension::D2)
    );
    assert_eq!(produced.loaded_plugin_assemblies, vec!["Acacia.Editor"]);
}

#[test]
fn the_default_declaration_producer_is_the_coreclr_one() {
    let producer_src = include_str!("../../managed_editor/producer.rs");
    let bootstrap_src = include_str!("../../managed_editor/bootstrap.rs");

    assert!(
        producer_src.contains("impl DeclarationProducer for CoreClrDeclarationProducer"),
        "the CoreCLR path must be one implementation of the producer trait"
    );
    assert!(
        producer_src.contains("    &CoreClrDeclarationProducer\n}"),
        "the host's default producer must stay the CoreCLR one"
    );
    assert!(
        bootstrap_src
            .contains("default_declaration_producer().startup_declarations(extra_plugin_assembly)"),
        "the host's startup entry point must go through the producer trait"
    );
}

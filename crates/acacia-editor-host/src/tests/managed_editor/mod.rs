use super::*;
use declarations::{parse_declarations, validate_declarations};

mod contract_snapshot;
pub(crate) mod declaration_differential;
mod project_reload;
mod rust_fixture;
mod rust_producer;
mod ticking;
mod window_state;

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
            "componentEditors": [],
            "loadedPluginAssemblies": ["Acacia.Editor"]
        }"#;

    let declarations: ManagedEditorDeclarations = serde_json::from_str(json).unwrap();
    validate_declarations(&declarations).unwrap();
    let creation = declarations.node_creations.first().unwrap();
    assert_eq!(
        acacia_node::engine::node_dimension_from_serialized_key(&creation.dimension),
        Some(acacia_editor::state::NodeDimension::D2)
    );
    assert_eq!(creation.menu_title(), "Camera2D");
    assert_eq!(creation.component_names(), vec!["Camera2D"]);
}

#[test]
fn a_failed_retirement_carries_the_managed_error() {
    assert!(retired(0, || unreachable!("a retirement that succeeded has no error")).is_ok());
    let managed = "System.InvalidOperationException: Routes are still cancelling; retry retirement after they settle";
    assert_eq!(
        retired(-2, || managed.to_owned()).unwrap_err().to_string(),
        format!("managed editor bootstrap returned code -2: {managed}")
    );
}

#[test]
fn rejects_unknown_node_dimension() {
    let declarations = ManagedEditorDeclarations {
        routes: Vec::new(),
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
            command_id: None,
        }],
        tools: Vec::new(),
        asset_actions: Vec::new(),
        asset_preview_providers: Vec::new(),
        overlays: Vec::new(),
        component_editors: Vec::new(),
        field_drawers: Vec::new(),
        build_processors: Vec::new(),
        asset_postprocessors: Vec::new(),
        hooks: Vec::new(),
        gizmos: Vec::new(),
        settings_pages: Vec::new(),
        graph_schemas: Vec::new(),
        graph_live_adapters: Vec::new(),
        graph_node_preview_providers: Vec::new(),
        loaded_plugin_assemblies: Vec::new(),
    };

    assert!(matches!(
        validate_declarations(&declarations),
        Err(acacia_script_manifest::editor::DeclarationError::UnsupportedDimension { .. })
    ));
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
        "componentEditors": [],
        "loadedPluginAssemblies": ["Acacia.Editor"]
    }"#;

struct FixedJsonProducer(&'static str);

impl DeclarationProducer for FixedJsonProducer {
    fn reload_declarations(
        &self,
        _extra_plugin_assembly: Option<&Path>,
        _window_state: Option<&super::EditorWindowStateLocation>,
        _engine_packages: &[String],
        validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
        _before_stop: &dyn Fn(),
        _after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
    ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
        let declarations = parse_declarations(self.0)?;
        validate(&declarations)?;
        Ok(declarations)
    }
}

#[test]
fn a_producer_yields_the_same_declarations_as_the_direct_parse() {
    let producer: &dyn DeclarationProducer = &FixedJsonProducer(PRODUCER_FIXTURE_JSON);

    let produced = producer.startup_declarations(None, None, &[], &|_| Ok(())).unwrap();
    let parsed_directly = parse_declarations(PRODUCER_FIXTURE_JSON).unwrap();

    assert_eq!(produced, parsed_directly);
    assert_eq!(produced.windows.len(), 1);
    assert_eq!(produced.commands.len(), 1);
    assert_eq!(
        acacia_node::engine::node_dimension_from_serialized_key(&produced.node_creations.first().unwrap().dimension),
        Some(acacia_editor::state::NodeDimension::D2)
    );
    assert_eq!(produced.loaded_plugin_assemblies, vec!["Acacia.Editor"]);
}

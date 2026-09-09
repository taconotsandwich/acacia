use serde::{Deserialize, Serialize};

/// One editor startup declaration document.
///
/// The shape is `Serialize` as well as `Deserialize` because not every producer
/// is handed a document: one that assembles the declarations itself (the Rust
/// producer walks a linkme slice) encodes this type to get the field names,
/// nesting and order the managed editor emits, then hands the bytes to
/// `parse_declarations` like any other producer. Serializing here is what
/// keeps the two producers on one set of field names.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManagedEditorDeclarations {
    #[serde(default)]
    pub windows: Vec<EditorWindowDeclaration>,
    #[serde(default)]
    pub commands: Vec<CommandDeclaration>,
    #[serde(default)]
    pub menu_items: Vec<MenuItemDeclaration>,
    #[serde(default)]
    pub shortcuts: Vec<ShortcutDeclaration>,
    #[serde(default)]
    pub node_creations: Vec<NodeCreationDeclaration>,
    #[serde(default)]
    pub tools: Vec<EditorToolDeclaration>,
    #[serde(default)]
    pub asset_actions: Vec<AssetActionDeclaration>,
    #[serde(default)]
    pub asset_preview_providers: Vec<AssetPreviewProviderDeclaration>,
    #[serde(default)]
    pub overlays: Vec<EditorOverlayDeclaration>,
    #[serde(default)]
    pub inspector_editors: Vec<InspectorEditorDeclaration>,
    #[serde(default)]
    pub build_processors: Vec<ManagedTypeDeclaration>,
    #[serde(default)]
    pub loaded_plugin_assemblies: Vec<String>,
}

impl ManagedEditorDeclarations {
    pub fn append(&mut self, other: Self) {
        self.windows.extend(other.windows);
        self.commands.extend(other.commands);
        self.menu_items.extend(other.menu_items);
        self.shortcuts.extend(other.shortcuts);
        self.node_creations.extend(other.node_creations);
        self.tools.extend(other.tools);
        self.asset_actions.extend(other.asset_actions);
        self.asset_preview_providers
            .extend(other.asset_preview_providers);
        self.overlays.extend(other.overlays);
        self.inspector_editors.extend(other.inspector_editors);
        self.build_processors.extend(other.build_processors);
        self.loaded_plugin_assemblies
            .extend(other.loaded_plugin_assemblies);
        self.loaded_plugin_assemblies.sort();
        self.loaded_plugin_assemblies.dedup();
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorWindowDeclaration {
    pub id: String,
    pub title: String,
    pub category: String,
    pub default_dock_area: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDeclaration {
    pub id: String,
    pub display_name: String,
    pub category: String,
    pub description: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuItemDeclaration {
    pub path: String,
    pub command_id: String,
    pub order: i32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutDeclaration {
    pub command_id: String,
    pub shortcut: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeCreationDeclaration {
    pub id: String,
    pub menu_path: String,
    pub display_name: String,
    pub dimension: String,
    #[serde(default)]
    pub components: Vec<ComponentTypeDeclaration>,
    pub icon_id: String,
    pub order: i32,
    pub placement: String,
}

impl NodeCreationDeclaration {
    pub fn menu_title(&self) -> String {
        self.menu_path
            .strip_prefix("Create/")
            .filter(|value| !value.is_empty())
            .unwrap_or(self.display_name.as_str())
            .to_string()
    }

    pub fn component_names(&self) -> Vec<&str> {
        self.components
            .iter()
            .map(|component| component.stable_id.as_str())
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentTypeDeclaration {
    pub stable_id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorToolDeclaration {
    pub id: String,
    pub display_name: String,
    pub tool: String,
    #[serde(default)]
    pub dimensions: Vec<String>,
    pub icon_id: String,
    pub order: i32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetActionDeclaration {
    pub id: String,
    pub menu_path: String,
    pub display_name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    pub icon_id: String,
    pub order: i32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetPreviewProviderDeclaration {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    pub order: i32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedTypeDeclaration {
    pub type_name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorOverlayDeclaration {
    pub id: String,
    pub title: String,
    pub mode: String,
    pub order: i32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectorEditorDeclaration {
    pub id: String,
    pub component_type: ComponentTypeDeclaration,
    pub display_name: String,
    pub priority: i32,
}

/// Decode one startup declaration document. Every declaration producer -- the
/// CoreCLR one today, any other later -- hands its JSON here so that all of
/// them share a single decoding and validation path.
pub fn parse_declarations(json: &str) -> Result<ManagedEditorDeclarations, DeclarationError> {
    let declarations: ManagedEditorDeclarations = serde_json::from_str(json)?;
    validate_declarations(&declarations)?;
    Ok(declarations)
}

pub fn validate_declarations(
    declarations: &ManagedEditorDeclarations,
) -> Result<(), DeclarationError> {
    for declaration in &declarations.node_creations {
        if !matches!(declaration.dimension.as_str(), "general" | "2d" | "3d") {
            return Err(DeclarationError::UnsupportedDimension {
                id: declaration.id.clone(),
                dimension: declaration.dimension.clone(),
            });
        }
    }
    for declaration in &declarations.windows {
        match declaration.default_dock_area.as_str() {
            "Left" | "Right" | "Top" | "Bottom" | "Center" | "Floating" => {}
            area => {
                return Err(DeclarationError::UnsupportedDockArea {
                    id: declaration.id.clone(),
                    area: area.to_string(),
                });
            }
        }
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum DeclarationError {
    #[error("editor declaration JSON was invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("editor declaration '{id}' has unsupported node dimension '{dimension}'")]
    UnsupportedDimension { id: String, dimension: String },
    #[error("editor window '{id}' has unsupported dock area '{area}'")]
    UnsupportedDockArea { id: String, area: String },
}

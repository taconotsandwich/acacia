#[cfg(feature = "json")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use serde::{Deserialize, Serialize};

mod asset_paths;
#[cfg(feature = "json")]
mod identities;
#[cfg(feature = "json")]
mod levels;
#[cfg(feature = "json")]
mod shortcut;

pub use asset_paths::{PACKAGE_SCHEME, package_asset_path, tool_icon_error};
#[cfg(feature = "json")]
use identities::validate_declaration_identities;
#[cfg(feature = "json")]
pub use levels::DeclarationLevel;
#[cfg(feature = "json")]
pub use shortcut::{ShortcutChord, ShortcutParseError};

/// One editor startup declaration document.
///
/// The shape is `Serialize` as well as `Deserialize` because not every producer
/// is handed a document: one that assembles the declarations itself (the Rust
/// producer walks a linkme slice) encodes this type to get the field names,
/// nesting and order the managed editor emits, then hands the bytes to
/// `parse_declarations` like any other producer. Serializing here is what
/// keeps the two producers on one set of field names.
#[cfg(feature = "json")]
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManagedEditorDeclarations {
    #[serde(default)]
    pub routes: Vec<RouteDeclaration>,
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
    pub component_editors: Vec<ComponentEditorDeclaration>,
    #[serde(default)]
    pub field_drawers: Vec<FieldDrawerDeclaration>,
    #[serde(default)]
    pub build_processors: Vec<ManagedTypeDeclaration>,
    #[serde(default)]
    pub asset_postprocessors: Vec<ManagedTypeDeclaration>,
    #[serde(default)]
    pub hooks: Vec<EditorHookDeclaration>,
    #[serde(default)]
    pub gizmos: Vec<GizmoDrawerDeclaration>,
    #[serde(default)]
    pub settings_pages: Vec<EditorSettingsPageDeclaration>,
    /// Graph domains whose schema, connection rule and validation a plugin
    /// provides.
    #[serde(default)]
    pub graph_schemas: Vec<GraphSchemaDeclaration>,
    /// Graph domains whose live runtime overlay adapter a plugin provides.
    #[serde(default)]
    pub graph_live_adapters: Vec<GraphLiveAdapterDeclaration>,
    /// Graph domains whose inline node preview provider a plugin provides.
    #[serde(default)]
    pub graph_node_preview_providers: Vec<GraphNodePreviewProviderDeclaration>,
    #[serde(default)]
    pub loaded_plugin_assemblies: Vec<String>,
}

#[cfg(feature = "json")]
impl ManagedEditorDeclarations {
    /// Compose `other` after this document. A name either declares is
    /// rejected before anything changes; a component editor or field drawer
    /// for one target is chosen by its [`DeclarationLevel`].
    pub fn append(&mut self, other: Self, producer: &str, other_producer: &str) -> Result<(), DeclarationError> {
        validate_declaration_values(self)?;
        validate_declaration_values(&other)?;
        validate_declarations_as(self, producer)?;
        validate_declarations_as(&other, other_producer)?;
        validate_declaration_identities([(self as &Self, producer), (&other, other_producer)], false)?;
        let component_editors = levels::merged(
            &self.component_editors,
            other.component_editors,
            producer,
            other_producer,
        )?;
        let field_drawers = levels::merged(&self.field_drawers, other.field_drawers, producer, other_producer)?;
        self.component_editors = component_editors;
        self.field_drawers = field_drawers;
        self.windows.extend(other.windows);
        self.routes.extend(other.routes);
        self.commands.extend(other.commands);
        self.menu_items.extend(other.menu_items);
        self.shortcuts.extend(other.shortcuts);
        self.node_creations.extend(other.node_creations);
        self.tools.extend(other.tools);
        self.asset_actions.extend(other.asset_actions);
        self.asset_preview_providers.extend(other.asset_preview_providers);
        self.overlays.extend(other.overlays);
        self.build_processors.extend(other.build_processors);
        self.asset_postprocessors.extend(other.asset_postprocessors);
        self.hooks.extend(other.hooks);
        self.gizmos.extend(other.gizmos);
        self.settings_pages.extend(other.settings_pages);
        self.graph_schemas.extend(other.graph_schemas);
        self.graph_live_adapters.extend(other.graph_live_adapters);
        self.graph_node_preview_providers
            .extend(other.graph_node_preview_providers);
        self.loaded_plugin_assemblies.extend(other.loaded_plugin_assemblies);
        self.loaded_plugin_assemblies.sort();
        self.loaded_plugin_assemblies.dedup();
        Ok(())
    }
}

#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RouteDeclaration {
    pub name: String,
    pub description: String,
    pub scope: String,
    pub kind: String,
    /// Whether an agent may list and run the route.
    pub agent: bool,
}

#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorWindowDeclaration {
    pub id: String,
    pub title: String,
    pub category: String,
    pub default_dock_area: String,
    #[serde(default)]
    pub instances: EditorWindowInstances,
    /// The assets this window opens from the asset browser.
    #[serde(default)]
    pub opens: Vec<EditorWindowOpens>,
}

/// An asset a window opens: its data type and its file extension, without the
/// dot. When several windows open one asset, the lowest `order` opens it.
#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorWindowOpens {
    pub data_type: String,
    pub extension: String,
    #[serde(default)]
    pub order: i32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum EditorWindowInstances {
    #[default]
    Single,
    Multiple,
}

#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDeclaration {
    pub id: String,
    pub display_name: String,
    pub category: String,
    pub description: String,
}

#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuItemDeclaration {
    pub path: String,
    pub command_id: String,
    pub order: i32,
}

#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutDeclaration {
    pub command_id: String,
    /// The chord, as in `Ctrl+Shift+B`; see [`ShortcutChord`].
    pub shortcut: String,
    /// The editor window the shortcut works in, by id; none for everywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

#[cfg(feature = "json")]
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
    /// The command the entry runs instead of creating the node itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
}

#[cfg(feature = "json")]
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

#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentTypeDeclaration {
    pub stable_id: String,
    pub display_name: String,
}

#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorToolDeclaration {
    pub id: String,
    /// Set by the engine declaration producer, never by project registrations.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub engine: bool,
    pub display_name: String,
    #[serde(default)]
    pub dimensions: Vec<String>,
    /// The tool button's image: a project asset path, as a script icon is
    /// given.
    pub icon: String,
    pub order: i32,
    /// The descriptor key of the component a selected node must hold for
    /// the tool to be active, when the tool targets one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_target: Option<String>,
}

#[cfg(feature = "json")]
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
    /// The command the action runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
}

#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetPreviewProviderDeclaration {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub data_types: Vec<String>,
    pub order: i32,
}

#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedTypeDeclaration {
    pub type_name: String,
    #[serde(default)]
    pub order: i32,
}

/// The editor hook kinds, in the order the editor runs them.
#[cfg(feature = "json")]
pub const EDITOR_HOOK_KINDS: [&str; 7] = [
    "codeDeinitializing",
    "codeUnloading",
    "codeLoaded",
    "codeInitializing",
    "exitingEditMode",
    "exitingPlayMode",
    "enteringEditMode",
];

/// A static method the editor runs at one lifecycle point.
#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorHookDeclaration {
    /// One of [`EDITOR_HOOK_KINDS`].
    pub kind: String,
    pub type_name: String,
    pub method: String,
    pub order: i32,
}

/// A static method that draws gizmos for the nodes carrying one component, in
/// the selection states it names.
#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GizmoDrawerDeclaration {
    /// The component's stable name, as the nodes' script tables key it.
    pub component: String,
    pub type_name: String,
    pub method: String,
    pub selected: bool,
    pub not_selected: bool,
}

#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorOverlayDeclaration {
    pub id: String,
    pub title: String,
    /// Whether the viewport displays the overlay until the user hides it.
    pub default_display: bool,
}

/// The scopes a settings page stores its values in.
#[cfg(feature = "json")]
pub const EDITOR_SETTINGS_SCOPES: [&str; 2] = ["project", "user"];

/// A page of the settings window, listed under its path.
#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorSettingsPageDeclaration {
    /// Slash-separated path the settings window lists the page under.
    pub path: String,
    /// One of [`EDITOR_SETTINGS_SCOPES`].
    pub scope: String,
    /// Words the settings search matches besides the path.
    pub keywords: Vec<String>,
}

/// A graph domain whose schema, connection rule and validation a plugin
/// provides.
#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphSchemaDeclaration {
    /// The domain's descriptor key.
    pub domain: String,
}

/// A graph domain whose live runtime overlay adapter a plugin provides.
#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphLiveAdapterDeclaration {
    /// The domain's descriptor key.
    pub domain: String,
}

/// A graph domain whose inline node preview provider a plugin provides.
#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphNodePreviewProviderDeclaration {
    /// The domain's descriptor key.
    pub domain: String,
}

/// The `ComponentEditor<T>` that edits one component type: the one a
/// project declares, else a package's, else the engine's.
#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentEditorDeclaration {
    /// The component's descriptor key.
    pub component_type: String,
    /// The editor's full type name.
    pub editor_type: String,
    /// The level of the code that declares it.
    pub level: DeclarationLevel,
    /// Whether the editor edits several selected nodes at once; false when
    /// the document leaves it out.
    #[serde(default)]
    pub supports_multi_edit: bool,
}

/// The `FieldDrawer` that draws the fields carrying one inspector attribute:
/// the one a project declares, else a package's, else the engine's.
#[cfg(feature = "json")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDrawerDeclaration {
    /// The attribute's descriptor key.
    pub attribute: String,
    /// The drawer's full type name.
    pub drawer_type: String,
    /// The level of the code that declares it.
    pub level: DeclarationLevel,
    /// Whether the drawer draws its field on several selected nodes at once;
    /// false when the document leaves it out.
    #[serde(default)]
    pub supports_multi_edit: bool,
}

/// Decode one startup declaration document. Every declaration producer -- the
/// CoreCLR one today, any other later -- hands its JSON here so that all of
/// them share a single decoding and validation path.
#[cfg(feature = "json")]
pub fn parse_declarations(json: &str) -> Result<ManagedEditorDeclarations, DeclarationError> {
    let declarations: ManagedEditorDeclarations = serde_json::from_str(json)?;
    validate_declarations(&declarations)?;
    Ok(declarations)
}

#[cfg(feature = "json")]
pub fn validate_declarations(declarations: &ManagedEditorDeclarations) -> Result<(), DeclarationError> {
    validate_declaration_values(declarations)?;
    validate_declarations_as(declarations, "startup document")
}

/// One producer declares each name, component editor target and field drawer
/// target once.
#[cfg(feature = "json")]
fn validate_declarations_as(declarations: &ManagedEditorDeclarations, producer: &str) -> Result<(), DeclarationError> {
    validate_declaration_identities([(declarations, producer)], true)
}

/// Dock areas supported by editor windows.
pub const EDITOR_DOCK_AREAS: &[&str] = &["Left", "Right", "Top", "Bottom", "Center", "Floating"];

/// Dimensions supported by editor tools and node-creation items.
pub const EDITOR_DIMENSIONS: &[&str] = &["general", "2d", "3d"];

/// Placements supported by node-creation items.
pub const EDITOR_PLACEMENTS: &[&str] = &["none", "transform2d", "transform3d"];

/// Tool ids reserved for the editor's built-in transform tools.
pub const EDITOR_BUILTIN_TOOL_IDS: [&str; 6] = ["select", "move", "rotate", "scale", "universal", "rect"];

/// Whether `id` is one of the editor's built-in tool ids.
pub fn is_builtin_tool_id(id: &str) -> bool {
    EDITOR_BUILTIN_TOOL_IDS.contains(&id)
}

/// Why an asset extension is invalid, if it is.
///
/// Matches `acacia_asset::normalize_importer_extension`: non-empty ASCII
/// letters, digits, `-` or `_` after at most one leading `.`.
pub fn asset_extension_error(extension: &str) -> Option<&'static str> {
    let bare = extension.strip_prefix('.').unwrap_or(extension);
    if bare.is_empty()
        || !bare
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Some("the extension must be ASCII letters, digits, '-' or '_' after an optional leading '.'");
    }
    None
}

/// Why `placement` is invalid for a node-creation item of `dimension`, if it is.
pub fn node_creation_placement_error(dimension: &str, placement: &str) -> Option<&'static str> {
    if !EDITOR_PLACEMENTS.contains(&placement) {
        return Some("placement must be 'none', 'transform2d', or 'transform3d'");
    }
    match (dimension, placement) {
        ("general", "none") | ("2d", "none" | "transform2d") | ("3d", "none" | "transform3d") => None,
        ("general", _) => Some("general node creations must use 'none' placement"),
        ("2d", "transform3d") => Some("2d node creations must not use 'transform3d' placement"),
        ("3d", "transform2d") => Some("3d node creations must not use 'transform2d' placement"),
        _ => None,
    }
}

/// Validate a `[MenuItem]` path: requires at least one `/`, non-empty segments, no surrounding whitespace.
#[cfg(feature = "json")]
pub fn menu_item_path_error(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return Some("the menu path must not be empty".to_string());
    }
    if path.trim() != path {
        return Some(format!(
            "menu path '{path}' must not have leading or trailing whitespace"
        ));
    }
    if path.split('/').any(|segment| segment.trim().is_empty()) {
        return Some(format!("menu path '{path}' must not contain empty segments"));
    }
    if !path.contains('/') {
        return Some(format!(
            "menu path '{path}' must name a menu and an item, as in 'Tools/Bake'"
        ));
    }
    None
}

/// Validate a `[SettingsPage]` path: non-empty, no surrounding whitespace, no empty segments.
#[cfg(feature = "json")]
pub fn settings_path_error(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return Some("the settings path must not be empty".to_owned());
    }
    if path.trim() != path {
        return Some(format!(
            "settings path '{path}' must not have leading or trailing whitespace"
        ));
    }
    if path.split('/').any(|segment| segment.trim().is_empty()) {
        return Some(format!("settings path '{path}' must not contain empty segments"));
    }
    None
}

/// Validate an editor declaration identifier: non-empty with no surrounding whitespace.
#[cfg(feature = "json")]
pub fn editor_id_error(id: &str, label: &str) -> Option<String> {
    if id.trim().is_empty() {
        return Some(format!("the {label} must not be empty"));
    }
    if id.trim() != id {
        return Some(format!("{label} '{id}' must not have leading or trailing whitespace"));
    }
    None
}

/// Why a window cannot open this data type and extension, if it cannot.
#[cfg(feature = "json")]
pub fn window_opens_error(data_type: &str, extension: &str) -> Option<&'static str> {
    if data_type.trim().is_empty() {
        return Some("the data type is empty");
    }
    if extension.is_empty()
        || extension.starts_with('.')
        || extension.contains(|c: char| c.is_whitespace() || c == '/' || c == '\\')
    {
        return Some("the extension must be a file extension without its dot");
    }
    None
}

#[cfg(feature = "json")]
fn validate_declaration_values(declarations: &ManagedEditorDeclarations) -> Result<(), DeclarationError> {
    for route in &declarations.routes {
        if !acacia_scripting_tools::is_valid_name(&route.name)
            || !matches!(route.scope.as_str(), "launcher" | "project" | "session" | "window")
            || !matches!(route.kind.as_str(), "query" | "mutation")
        {
            return Err(DeclarationError::InvalidRoute {
                name: route.name.clone(),
            });
        }
    }
    for declaration in &declarations.node_creations {
        if !EDITOR_DIMENSIONS.contains(&declaration.dimension.as_str()) {
            return Err(DeclarationError::UnsupportedDimension {
                id: declaration.id.clone(),
                dimension: declaration.dimension.clone(),
            });
        }
        if let Some(reason) = node_creation_placement_error(&declaration.dimension, &declaration.placement) {
            return Err(DeclarationError::UnsupportedPlacement {
                id: declaration.id.clone(),
                dimension: declaration.dimension.clone(),
                placement: declaration.placement.clone(),
                reason,
            });
        }
    }
    for declaration in &declarations.hooks {
        if !EDITOR_HOOK_KINDS.contains(&declaration.kind.as_str()) {
            return Err(DeclarationError::UnsupportedHookKind {
                type_name: declaration.type_name.clone(),
                method: declaration.method.clone(),
                kind: declaration.kind.clone(),
            });
        }
    }
    for declaration in &declarations.gizmos {
        if declaration.component.is_empty() || !(declaration.selected || declaration.not_selected) {
            return Err(DeclarationError::UnsupportedGizmoDrawer {
                type_name: declaration.type_name.clone(),
                method: declaration.method.clone(),
            });
        }
    }
    for declaration in &declarations.settings_pages {
        if !EDITOR_SETTINGS_SCOPES.contains(&declaration.scope.as_str()) {
            return Err(DeclarationError::UnsupportedSettingsScope {
                path: declaration.path.clone(),
                scope: declaration.scope.clone(),
            });
        }
    }
    for declaration in &declarations.shortcuts {
        if let Err(reason) = ShortcutChord::parse(&declaration.shortcut) {
            return Err(DeclarationError::InvalidShortcut {
                command_id: declaration.command_id.clone(),
                shortcut: declaration.shortcut.clone(),
                reason,
            });
        }
    }
    for declaration in &declarations.windows {
        if !EDITOR_DOCK_AREAS.contains(&declaration.default_dock_area.as_str()) {
            return Err(DeclarationError::UnsupportedDockArea {
                id: declaration.id.clone(),
                area: declaration.default_dock_area.clone(),
            });
        }
        for opens in &declaration.opens {
            if let Some(reason) = window_opens_error(&opens.data_type, &opens.extension) {
                return Err(DeclarationError::InvalidWindowOpens {
                    id: declaration.id.clone(),
                    data_type: opens.data_type.clone(),
                    extension: opens.extension.clone(),
                    reason,
                });
            }
        }
    }
    for declaration in &declarations.tools {
        if is_builtin_tool_id(&declaration.id) {
            return Err(DeclarationError::BuiltinToolId {
                id: declaration.id.clone(),
            });
        }
        let builtin = declaration.engine
            && declaration.icon.strip_prefix("builtin:").is_some_and(|name| {
                !name.is_empty()
                    && name
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            });
        if let Some(reason) = tool_icon_error(&declaration.icon).filter(|_| !builtin) {
            return Err(DeclarationError::UnsupportedToolIcon {
                id: declaration.id.clone(),
                icon: declaration.icon.clone(),
                reason,
            });
        }
        if declaration
            .component_target
            .as_deref()
            .is_some_and(|target| target.trim().is_empty())
        {
            return Err(DeclarationError::EmptyToolTarget {
                id: declaration.id.clone(),
            });
        }
    }
    for declaration in &declarations.asset_actions {
        for extension in &declaration.extensions {
            if let Some(reason) = asset_extension_error(extension) {
                return Err(DeclarationError::InvalidAssetExtension {
                    kind: "asset action",
                    id: declaration.id.clone(),
                    extension: extension.clone(),
                    reason,
                });
            }
        }
    }
    for declaration in &declarations.asset_preview_providers {
        for extension in &declaration.extensions {
            if let Some(reason) = asset_extension_error(extension) {
                return Err(DeclarationError::InvalidAssetExtension {
                    kind: "asset preview provider",
                    id: declaration.id.clone(),
                    extension: extension.clone(),
                    reason,
                });
            }
        }
    }
    Ok(())
}

#[cfg(feature = "json")]
#[derive(Debug, thiserror::Error)]
pub enum DeclarationError {
    #[error("invalid route declaration '{name}'")]
    InvalidRoute { name: String },
    #[error("editor declaration JSON was invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("editor declaration '{id}' has unsupported node dimension '{dimension}'")]
    UnsupportedDimension { id: String, dimension: String },
    #[error("editor declaration '{id}' has unsupported placement '{placement}' for dimension '{dimension}': {reason}")]
    UnsupportedPlacement {
        id: String,
        dimension: String,
        placement: String,
        reason: &'static str,
    },
    #[error("editor window '{id}' has unsupported dock area '{area}'")]
    UnsupportedDockArea { id: String, area: String },
    #[error("editor window '{id}' opens '{data_type}' assets with extension '{extension}': {reason}")]
    InvalidWindowOpens {
        id: String,
        data_type: String,
        extension: String,
        reason: &'static str,
    },
    #[error("editor tool '{id}' uses a built-in tool id")]
    BuiltinToolId { id: String },
    #[error("editor tool '{id}' has icon '{icon}', which is not a project or package asset path: {reason}")]
    UnsupportedToolIcon {
        id: String,
        icon: String,
        reason: &'static str,
    },
    #[error("editor tool '{id}' has an empty component target")]
    EmptyToolTarget { id: String },
    #[error("editor {kind} '{id}' has invalid extension '{extension}': {reason}")]
    InvalidAssetExtension {
        kind: &'static str,
        id: String,
        extension: String,
        reason: &'static str,
    },
    #[error("editor shortcut '{shortcut}' for command '{command_id}' is not a chord: {reason}")]
    InvalidShortcut {
        command_id: String,
        shortcut: String,
        #[source]
        reason: ShortcutParseError,
    },
    #[error("editor hook '{type_name}.{method}' has unsupported kind '{kind}'")]
    UnsupportedHookKind {
        type_name: String,
        method: String,
        kind: String,
    },
    #[error("gizmo drawer '{type_name}.{method}' must name a component and draw when selected, not selected or both")]
    UnsupportedGizmoDrawer { type_name: String, method: String },
    #[error("editor settings page '{path}' has unsupported scope '{scope}'")]
    UnsupportedSettingsScope { path: String, scope: String },
    #[error("duplicate editor {kind} identity '{id}' declared by '{first_producer}' and '{second_producer}'")]
    DuplicateIdentity {
        kind: &'static str,
        id: String,
        first_producer: String,
        second_producer: String,
    },
}

#[cfg(all(test, feature = "json"))]
#[path = "tests/editor_collisions.rs"]
mod collision_tests;

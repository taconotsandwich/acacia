use std::{borrow::Cow, collections::BTreeMap};

use serde::{Deserialize, Serialize};

mod shortcut;

pub use shortcut::ShortcutChord;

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
    #[serde(default)]
    pub loaded_plugin_assemblies: Vec<String>,
}

impl ManagedEditorDeclarations {
    pub fn append(
        &mut self,
        other: Self,
        producer: &str,
        other_producer: &str,
    ) -> Result<(), DeclarationError> {
        validate_declaration_values(self)?;
        validate_declaration_values(&other)?;
        validate_declaration_identities([(self as &Self, producer), (&other, other_producer)])?;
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
        self.component_editors.extend(other.component_editors);
        self.field_drawers.extend(other.field_drawers);
        self.build_processors.extend(other.build_processors);
        self.asset_postprocessors.extend(other.asset_postprocessors);
        self.hooks.extend(other.hooks);
        self.gizmos.extend(other.gizmos);
        self.settings_pages.extend(other.settings_pages);
        self.loaded_plugin_assemblies
            .extend(other.loaded_plugin_assemblies);
        self.loaded_plugin_assemblies.sort();
        self.loaded_plugin_assemblies.dedup();
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorWindowDeclaration {
    pub id: String,
    pub title: String,
    pub category: String,
    pub default_dock_area: String,
    #[serde(default)]
    pub instances: EditorWindowInstances,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum EditorWindowInstances {
    #[default]
    Single,
    Multiple,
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
    /// The chord, as in `Ctrl+Shift+B`; see [`ShortcutChord`].
    pub shortcut: String,
    /// The editor window the shortcut works in, by id; none for everywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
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
    /// The command the entry runs instead of creating the node itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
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

/// The editor hook kinds, in the order the editor runs them.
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

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorOverlayDeclaration {
    pub id: String,
    pub title: String,
    /// Whether the viewport displays the overlay until the user hides it.
    pub default_display: bool,
}

/// The scopes a settings page stores its values in.
pub const EDITOR_SETTINGS_SCOPES: [&str; 2] = ["project", "user"];

/// A page of the settings window, listed under its path.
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

/// The `ComponentEditor<T>` that edits one component type: the one a
/// project declares, else a package's, else the engine's.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentEditorDeclaration {
    /// The component's descriptor key.
    pub component_type: String,
    /// The editor's full type name.
    pub editor_type: String,
}

/// The `FieldDrawer` that draws the fields carrying one inspector attribute:
/// the one a project declares, else a package's, else the engine's.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDrawerDeclaration {
    /// The attribute's descriptor key.
    pub attribute: String,
    /// The drawer's full type name.
    pub drawer_type: String,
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
    validate_declaration_values(declarations)?;
    validate_declaration_identities([(declarations, "startup document")])
}

fn validate_declaration_values(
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
    for declaration in &declarations.tools {
        let builtin = declaration.engine
            && declaration
                .icon
                .strip_prefix("builtin:")
                .is_some_and(|name| {
                    !name.is_empty()
                        && name
                            .bytes()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                });
        if let Some(reason) = project_asset_path_error(&declaration.icon).filter(|_| !builtin) {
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
    Ok(())
}

/// Why `path` is not a project asset path (`assets/` then one or more
/// segments, forward slashes, no `.` or `..`), or `None` when it is one. A
/// script icon follows the same rule; whether the asset exists is checked
/// when the editor loads the declarations.
fn project_asset_path_error(path: &str) -> Option<&'static str> {
    if path
        .chars()
        .any(|c| (c.is_whitespace() && c != ' ') || c.is_control())
        || path.trim() != path
    {
        return Some("it has padding or control characters");
    }
    if path.contains('\\') {
        return Some("it must use forward slashes");
    }
    let Some(rest) = path.strip_prefix("assets/") else {
        return Some("it must start with assets/");
    };
    if rest
        .split('/')
        .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Some("it must name a file without empty, . or .. segments");
    }
    None
}

fn validate_declaration_identities<'a>(
    documents: impl IntoIterator<Item = (&'a ManagedEditorDeclarations, &'a str)>,
) -> Result<(), DeclarationError> {
    let mut owners = BTreeMap::new();
    for (declarations, producer) in documents {
        for (kind, id) in declaration_identities(declarations) {
            if let Some(first_producer) = owners.insert((kind, id.clone()), producer) {
                return Err(DeclarationError::DuplicateIdentity {
                    kind,
                    id: id.to_string(),
                    first_producer: first_producer.to_string(),
                    second_producer: producer.to_string(),
                });
            }
        }
    }
    Ok(())
}

fn declaration_identities(
    declarations: &ManagedEditorDeclarations,
) -> impl Iterator<Item = (&'static str, Cow<'_, str>)> {
    declarations
        .windows
        .iter()
        .map(|entry| ("window", entry.id.as_str()))
        .chain(
            declarations
                .commands
                .iter()
                .map(|entry| ("command", entry.id.as_str())),
        )
        .chain(
            declarations
                .menu_items
                .iter()
                .map(|entry| ("menu item", entry.path.as_str())),
        )
        .chain(
            declarations
                .shortcuts
                .iter()
                .map(|entry| ("shortcut command", entry.command_id.as_str())),
        )
        .map(|(kind, id)| (kind, Cow::Borrowed(id)))
        .chain(
            declarations
                .shortcuts
                .iter()
                .map(|entry| ("shortcut chord", chord_identity(entry))),
        )
        .chain(
            declarations
                .node_creations
                .iter()
                .map(|entry| ("node creation", Cow::Borrowed(entry.id.as_str()))),
        )
        .chain(
            declarations
                .tools
                .iter()
                .map(|entry| ("tool", Cow::Borrowed(entry.id.as_str()))),
        )
        .chain(
            declarations
                .asset_actions
                .iter()
                .map(|entry| ("asset action", Cow::Borrowed(entry.id.as_str()))),
        )
        .chain(
            declarations
                .asset_preview_providers
                .iter()
                .map(|entry| ("asset preview provider", Cow::Borrowed(entry.id.as_str()))),
        )
        .chain(
            declarations
                .overlays
                .iter()
                .map(|entry| ("overlay", Cow::Borrowed(entry.id.as_str()))),
        )
        .chain(declarations.component_editors.iter().map(|entry| {
            (
                "component editor",
                Cow::Borrowed(entry.component_type.as_str()),
            )
        }))
        .chain(
            declarations
                .field_drawers
                .iter()
                .map(|entry| ("field drawer", Cow::Borrowed(entry.attribute.as_str()))),
        )
        .chain(
            declarations
                .build_processors
                .iter()
                .map(|entry| ("build processor", Cow::Borrowed(entry.type_name.as_str()))),
        )
        .chain(declarations.asset_postprocessors.iter().map(|entry| {
            (
                "asset postprocessor",
                Cow::Borrowed(entry.type_name.as_str()),
            )
        }))
        .chain(
            declarations
                .settings_pages
                .iter()
                .map(|entry| ("settings page", Cow::Borrowed(entry.path.as_str()))),
        )
}

/// Two spellings of one chord are one chord, and the same chord in two
/// windows is two shortcuts.
fn chord_identity(declaration: &ShortcutDeclaration) -> Cow<'_, str> {
    let chord = ShortcutChord::parse(&declaration.shortcut)
        .map_or_else(|_| declaration.shortcut.clone(), |chord| chord.to_string());
    match &declaration.context {
        Some(window) => Cow::Owned(format!("{chord} in {window}")),
        None => Cow::Owned(chord),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DeclarationError {
    #[error("editor declaration JSON was invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("editor declaration '{id}' has unsupported node dimension '{dimension}'")]
    UnsupportedDimension { id: String, dimension: String },
    #[error("editor window '{id}' has unsupported dock area '{area}'")]
    UnsupportedDockArea { id: String, area: String },
    #[error("editor tool '{id}' has icon '{icon}', which is not a project asset path: {reason}")]
    UnsupportedToolIcon {
        id: String,
        icon: String,
        reason: &'static str,
    },
    #[error("editor tool '{id}' has an empty component target")]
    EmptyToolTarget { id: String },
    #[error("editor shortcut '{shortcut}' for command '{command_id}' is not a chord: {reason}")]
    InvalidShortcut {
        command_id: String,
        shortcut: String,
        reason: String,
    },
    #[error("editor hook '{type_name}.{method}' has unsupported kind '{kind}'")]
    UnsupportedHookKind {
        type_name: String,
        method: String,
        kind: String,
    },
    #[error(
        "gizmo drawer '{type_name}.{method}' must name a component and draw when selected, not selected or both"
    )]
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

#[cfg(test)]
#[path = "tests/editor_collisions.rs"]
mod collision_tests;

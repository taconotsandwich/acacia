use std::path::Path;

use acacia_script_rs::editor::{
    EditorAssetAction, EditorAssetPreviewProvider, EditorBuildProcessor, EditorCommand,
    EditorComponentType, EditorDeclaration, EditorDeclarationKind, EditorInspectorEditor,
    EditorMenuItem, EditorNodeCreation, EditorOverlay, EditorShortcut, EditorTool, EditorWindow,
    EDITOR_DECLARATIONS,
};

use super::declarations::{
    parse_declarations, AssetActionDeclaration, AssetPreviewProviderDeclaration,
    CommandDeclaration, ComponentTypeDeclaration, EditorOverlayDeclaration, EditorToolDeclaration,
    EditorWindowDeclaration, InspectorEditorDeclaration, ManagedEditorDeclarations,
    ManagedTypeDeclaration, MenuItemDeclaration, NodeCreationDeclaration, ShortcutDeclaration,
};
use super::producer::DeclarationProducer;
use super::ManagedEditorLoadError;

/// The producer that builds the editor's startup declarations from the Rust
/// plugins linked into this binary.
///
/// A Rust plugin declares its editor surface as plain `'static` data appended
/// to `acacia_script_rs::editor::EDITOR_DECLARATIONS`, exactly the way it
/// contributes script records: the plugin is compiled into the same cargo graph
/// as the host, and the host walks the slice once. This producer walks it,
/// encodes the same JSON document the managed editor emits - the same eleven
/// camelCase lists, the same nesting - and decodes it through the one shared
/// path in [`super::declarations`], so a Rust plugin's declarations are parsed
/// and validated by the code that parses the C# ones.
///
/// The document is deterministic. Link order over a distributed slice is not
/// defined, so every list is sorted by its declaration's own identity (id, or
/// menu path and command for a menu item, or command and chord for a shortcut)
/// with the declaring plugin's name as the tiebreak, before anything is
/// encoded.
///
/// `loadedPluginAssemblies` names the plugins that contributed at least one
/// declaration, sorted and deduplicated. A Rust plugin has no assembly: it is
/// compiled into this binary, so the closest analogue of the managed side's
/// loaded assembly name is the plugin name each declaration carries.
///
/// The CoreCLR producer remains the host's default; this one is the seam the
/// Rust editor-extension path is built on.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LinkedRustDeclarationProducer;

impl LinkedRustDeclarationProducer {
    /// The startup declaration document this producer emits, as the JSON bytes
    /// a producer hands to the shared decoder. Exposed because the document,
    /// not the decoded struct, is what a C#-versus-Rust differential test can
    /// compare.
    pub fn startup_declarations_json(&self) -> Result<String, ManagedEditorLoadError> {
        declarations_json(&EDITOR_DECLARATIONS)
    }
}

impl DeclarationProducer for LinkedRustDeclarationProducer {
    /// `extra_plugin_assembly` names a compiled managed assembly, which a Rust
    /// plugin never is, so it is accepted and ignored.
    fn startup_declarations(
        &self,
        _extra_plugin_assembly: Option<&Path>,
    ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
        parse_declarations(&self.startup_declarations_json()?)
    }
}

/// Encode `entries` as the startup declaration document.
fn declarations_json(entries: &[EditorDeclaration]) -> Result<String, ManagedEditorLoadError> {
    serde_json::to_string(&declarations_from(entries)).map_err(ManagedEditorLoadError::Json)
}

/// Group `entries` into the eleven declaration lists, in a stable order.
///
/// The entries are sorted once, by [`ordering_key`], and then appended in that
/// order; because the key leads with the kind, each list comes out sorted by
/// the rest of the key without a second pass.
fn declarations_from(entries: &[EditorDeclaration]) -> ManagedEditorDeclarations {
    let mut sorted: Vec<EditorDeclaration> = entries.to_vec();
    sorted.sort_by_key(ordering_key);

    let mut document = ManagedEditorDeclarations::default();
    let mut plugins: Vec<&'static str> = Vec::with_capacity(sorted.len());
    for entry in &sorted {
        plugins.push(entry.plugin);
        match &entry.kind {
            EditorDeclarationKind::Window(window) => document.windows.push(window_of(window)),
            EditorDeclarationKind::Command(command) => document.commands.push(command_of(command)),
            EditorDeclarationKind::MenuItem(item) => document.menu_items.push(menu_item_of(item)),
            EditorDeclarationKind::Shortcut(shortcut) => {
                document.shortcuts.push(shortcut_of(shortcut));
            }
            EditorDeclarationKind::NodeCreation(creation) => {
                document.node_creations.push(node_creation_of(creation));
            }
            EditorDeclarationKind::Tool(tool) => document.tools.push(tool_of(tool)),
            EditorDeclarationKind::AssetAction(action) => {
                document.asset_actions.push(asset_action_of(action));
            }
            EditorDeclarationKind::AssetPreviewProvider(provider) => {
                document
                    .asset_preview_providers
                    .push(asset_preview_provider_of(provider));
            }
            EditorDeclarationKind::Overlay(overlay) => document.overlays.push(overlay_of(overlay)),
            EditorDeclarationKind::InspectorEditor(editor) => {
                document.inspector_editors.push(inspector_editor_of(editor));
            }
            EditorDeclarationKind::BuildProcessor(processor) => {
                document
                    .build_processors
                    .push(build_processor_of(processor));
            }
        }
    }

    plugins.sort_unstable();
    plugins.dedup();
    document.loaded_plugin_assemblies = plugins.iter().map(|plugin| plugin.to_string()).collect();
    document
}

/// The total order the document is emitted in: kind first (so one sort fills
/// every list), then the declaration's own identity, then the declaring plugin
/// so two plugins claiming one id still order the same way on every link.
fn ordering_key(entry: &EditorDeclaration) -> (u8, &'static str, &'static str, &'static str) {
    let (kind, primary, secondary) = match &entry.kind {
        EditorDeclarationKind::Window(window) => (0, window.id, ""),
        EditorDeclarationKind::Command(command) => (1, command.id, ""),
        EditorDeclarationKind::MenuItem(item) => (2, item.path, item.command_id),
        EditorDeclarationKind::Shortcut(shortcut) => (3, shortcut.command_id, shortcut.shortcut),
        EditorDeclarationKind::NodeCreation(creation) => (4, creation.id, ""),
        EditorDeclarationKind::Tool(tool) => (5, tool.id, ""),
        EditorDeclarationKind::AssetAction(action) => (6, action.id, ""),
        EditorDeclarationKind::AssetPreviewProvider(provider) => (7, provider.id, ""),
        EditorDeclarationKind::Overlay(overlay) => (8, overlay.id, ""),
        EditorDeclarationKind::InspectorEditor(editor) => (9, editor.id, ""),
        EditorDeclarationKind::BuildProcessor(processor) => (10, processor.type_name, ""),
    };
    (kind, primary, secondary, entry.plugin)
}

fn window_of(window: &EditorWindow) -> EditorWindowDeclaration {
    EditorWindowDeclaration {
        id: window.id.to_string(),
        title: window.title.to_string(),
        category: window.category.to_string(),
        default_dock_area: window.default_dock_area.to_string(),
    }
}

fn command_of(command: &EditorCommand) -> CommandDeclaration {
    CommandDeclaration {
        id: command.id.to_string(),
        display_name: command.display_name.to_string(),
        category: command.category.to_string(),
        description: command.description.to_string(),
    }
}

fn menu_item_of(item: &EditorMenuItem) -> MenuItemDeclaration {
    MenuItemDeclaration {
        path: item.path.to_string(),
        command_id: item.command_id.to_string(),
        order: item.order,
    }
}

fn shortcut_of(shortcut: &EditorShortcut) -> ShortcutDeclaration {
    ShortcutDeclaration {
        command_id: shortcut.command_id.to_string(),
        shortcut: shortcut.shortcut.to_string(),
    }
}

fn node_creation_of(creation: &EditorNodeCreation) -> NodeCreationDeclaration {
    NodeCreationDeclaration {
        id: creation.id.to_string(),
        menu_path: creation.menu_path.to_string(),
        display_name: creation.display_name.to_string(),
        dimension: creation.dimension.to_string(),
        components: creation.components.iter().map(component_of).collect(),
        icon_id: creation.icon_id.to_string(),
        order: creation.order,
        placement: creation.placement.to_string(),
    }
}

fn tool_of(tool: &EditorTool) -> EditorToolDeclaration {
    EditorToolDeclaration {
        id: tool.id.to_string(),
        display_name: tool.display_name.to_string(),
        tool: tool.tool.to_string(),
        dimensions: strings_of(tool.dimensions),
        icon_id: tool.icon_id.to_string(),
        order: tool.order,
    }
}

fn asset_action_of(action: &EditorAssetAction) -> AssetActionDeclaration {
    AssetActionDeclaration {
        id: action.id.to_string(),
        menu_path: action.menu_path.to_string(),
        display_name: action.display_name.to_string(),
        extensions: strings_of(action.extensions),
        icon_id: action.icon_id.to_string(),
        order: action.order,
    }
}

fn asset_preview_provider_of(
    provider: &EditorAssetPreviewProvider,
) -> AssetPreviewProviderDeclaration {
    AssetPreviewProviderDeclaration {
        id: provider.id.to_string(),
        display_name: provider.display_name.to_string(),
        extensions: strings_of(provider.extensions),
        order: provider.order,
    }
}

fn overlay_of(overlay: &EditorOverlay) -> EditorOverlayDeclaration {
    EditorOverlayDeclaration {
        id: overlay.id.to_string(),
        title: overlay.title.to_string(),
        mode: overlay.mode.to_string(),
        order: overlay.order,
    }
}

fn inspector_editor_of(editor: &EditorInspectorEditor) -> InspectorEditorDeclaration {
    InspectorEditorDeclaration {
        id: editor.id.to_string(),
        component_type: component_of(&editor.component_type),
        display_name: editor.display_name.to_string(),
        priority: editor.priority,
    }
}

fn build_processor_of(processor: &EditorBuildProcessor) -> ManagedTypeDeclaration {
    ManagedTypeDeclaration {
        type_name: processor.type_name.to_string(),
    }
}

fn component_of(component: &EditorComponentType) -> ComponentTypeDeclaration {
    ComponentTypeDeclaration {
        stable_id: component.stable_id.to_string(),
        display_name: component.display_name.to_string(),
    }
}

fn strings_of(values: &[&'static str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[cfg(test)]
#[path = "../tests/managed_editor/rust_producer/mod.rs"]
mod tests;

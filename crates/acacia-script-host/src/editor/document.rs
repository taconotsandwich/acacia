use super::{
    EditorAssetAction, EditorAssetPreviewProvider, EditorCommand, EditorComponentEditor, EditorComponentType,
    EditorDeclaration, EditorDeclarationKind, EditorGizmoDrawer, EditorHook, EditorMenuItem, EditorNodeCreation,
    EditorOverlayDescriptor, EditorSettingsPage, EditorShortcut, EditorToolDescriptor, EditorWindowDescriptor,
};

use acacia_script_manifest::editor::{
    AssetActionDeclaration, AssetPreviewProviderDeclaration, CommandDeclaration, ComponentEditorDeclaration,
    ComponentTypeDeclaration, DeclarationLevel, EDITOR_HOOK_KINDS, EditorHookDeclaration, EditorOverlayDeclaration,
    EditorSettingsPageDeclaration, EditorToolDeclaration, EditorWindowDeclaration, GizmoDrawerDeclaration,
    GraphLiveAdapterDeclaration, GraphNodePreviewProviderDeclaration, GraphSchemaDeclaration,
    ManagedEditorDeclarations, ManagedTypeDeclaration, MenuItemDeclaration, NodeCreationDeclaration,
    ShortcutDeclaration,
};
use alloc::borrow::Cow;

/// Encode `entries`, declared at `level`, as the startup declaration document.
pub fn declarations_json(entries: &[EditorDeclaration], level: DeclarationLevel) -> Result<String, serde_json::Error> {
    serde_json::to_string(&declarations_from(entries, level))
}

/// Group `entries`, declared at `level`, into declaration lists, in a stable
/// order.
///
/// The entries are sorted once, by [`ordering_key`], and then appended in that
/// order; because the key leads with the kind, each list comes out sorted by
/// the rest of the key without a second pass. Hooks then take the run order:
/// by hook kind and `order`, ties kept in that name order. Component editors
/// and field drawers say no multi-edit support here: a method of their type
/// says it, which `acacia-editor-rs` asks when it renders the document.
pub fn declarations_from(entries: &[EditorDeclaration], level: DeclarationLevel) -> ManagedEditorDeclarations {
    let sorted = ordered_declarations(entries);

    let mut document = ManagedEditorDeclarations::default();
    let mut plugins: Vec<&'static str> = Vec::with_capacity(sorted.len());
    for entry in &sorted {
        plugins.push(entry.plugin);
        match &entry.kind {
            EditorDeclarationKind::Route(route) => {
                document.routes.push(acacia_script_manifest::editor::RouteDeclaration {
                    name: route.name.into(),
                    description: route.description.into(),
                    scope: route.scope.into(),
                    kind: route.kind.into(),
                    agent: route.agent,
                })
            }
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
            EditorDeclarationKind::ComponentEditor(editor) => {
                document.component_editors.push(component_editor_of(editor, level));
            }
            EditorDeclarationKind::FieldDrawer(drawer) => {
                document
                    .field_drawers
                    .push(acacia_script_manifest::editor::FieldDrawerDeclaration {
                        attribute: crate::inspector_keys::inspector_attribute_key(drawer.attribute),
                        drawer_type: drawer.drawer_type.into(),
                        level,
                        supports_multi_edit: drawer.supports_multi_edit,
                    });
            }
            EditorDeclarationKind::BuildProcessor(processor) => {
                document
                    .build_processors
                    .push(processor_of(processor.type_name, processor.order));
            }
            EditorDeclarationKind::AssetPostprocessor(processor) => {
                document
                    .asset_postprocessors
                    .push(processor_of(processor.type_name, processor.order));
            }
            EditorDeclarationKind::Hook(hook) => document.hooks.push(hook_of(hook)),
            EditorDeclarationKind::GizmoDrawer(drawer) => document.gizmos.push(gizmo_of(drawer)),
            EditorDeclarationKind::SettingsPage(page) => {
                document.settings_pages.push(settings_page_of(page));
            }
            EditorDeclarationKind::GraphSchema(schema) => {
                document.graph_schemas.push(GraphSchemaDeclaration {
                    domain: schema.domain.to_string(),
                });
            }
            EditorDeclarationKind::GraphLiveAdapter(adapter) => {
                document.graph_live_adapters.push(GraphLiveAdapterDeclaration {
                    domain: adapter.domain.to_string(),
                });
            }
            EditorDeclarationKind::GraphNodePreviewProvider(provider) => {
                document
                    .graph_node_preview_providers
                    .push(GraphNodePreviewProviderDeclaration {
                        domain: provider.domain.to_string(),
                    });
            }
        }
    }

    document.build_processors.sort_by_key(|processor| processor.order);
    document.asset_postprocessors.sort_by_key(|processor| processor.order);
    document
        .hooks
        .sort_by_key(|hook| (hook_kind_index(&hook.kind), hook.order));

    plugins.sort_unstable();
    plugins.dedup();
    document.loaded_plugin_assemblies = plugins.iter().map(|plugin| plugin.to_string()).collect();
    document
}

#[doc(hidden)]
pub fn ordered_declarations(entries: &[EditorDeclaration]) -> Vec<&EditorDeclaration> {
    let mut sorted: Vec<_> = entries.iter().collect();
    sorted.sort_by_cached_key(|entry| ordering_key(entry));
    sorted
}

/// The total order the document is emitted in: kind first (so one sort fills
/// every list), then the declaration's own identity, then the declaring plugin
/// so two plugins claiming one id still order the same way on every link.
fn ordering_key(entry: &EditorDeclaration) -> (u8, Cow<'static, str>, &'static str, &'static str) {
    let (kind, primary, secondary) = match &entry.kind {
        EditorDeclarationKind::Route(route) => (17, route.name, ""),
        EditorDeclarationKind::Window(window) => (0, window.id, ""),
        EditorDeclarationKind::Command(command) => (1, command.id, ""),
        EditorDeclarationKind::MenuItem(item) => (2, item.path, item.command_id),
        EditorDeclarationKind::Shortcut(shortcut) => (3, shortcut.command_id, shortcut.shortcut),
        EditorDeclarationKind::NodeCreation(creation) => (4, creation.id, ""),
        EditorDeclarationKind::Tool(tool) => (5, tool.id, ""),
        EditorDeclarationKind::AssetAction(action) => (6, action.id, ""),
        EditorDeclarationKind::AssetPreviewProvider(provider) => (7, provider.id, ""),
        EditorDeclarationKind::Overlay(overlay) => (8, overlay.id, ""),
        EditorDeclarationKind::ComponentEditor(editor) => (9, editor.component_type, ""),
        EditorDeclarationKind::BuildProcessor(processor) => (10, processor.type_name, ""),
        EditorDeclarationKind::AssetPostprocessor(processor) => (11, processor.type_name, ""),
        EditorDeclarationKind::Hook(hook) => (12, hook.type_name, hook.method),
        EditorDeclarationKind::GizmoDrawer(drawer) => (13, drawer.type_name, drawer.method),
        EditorDeclarationKind::SettingsPage(page) => (14, page.path, ""),
        EditorDeclarationKind::FieldDrawer(drawer) => (15, drawer.attribute, drawer.drawer_type),
        EditorDeclarationKind::GraphSchema(schema) => (16, schema.domain, ""),
        EditorDeclarationKind::GraphLiveAdapter(adapter) => (18, adapter.domain, ""),
        EditorDeclarationKind::GraphNodePreviewProvider(provider) => (19, provider.domain, ""),
    };
    let primary = match entry.kind {
        EditorDeclarationKind::FieldDrawer(drawer) => {
            Cow::Owned(crate::inspector_keys::inspector_attribute_key(drawer.attribute))
        }
        _ => Cow::Borrowed(primary),
    };
    (kind, primary, secondary, entry.plugin)
}

fn window_of(window: &EditorWindowDescriptor) -> EditorWindowDeclaration {
    EditorWindowDeclaration {
        id: window.id.to_string(),
        title: window.title.to_string(),
        category: window.category.to_string(),
        default_dock_area: window.default_dock_area.to_string(),
        instances: window.instances,
        opens: window
            .opens
            .iter()
            .map(|opens| acacia_script_manifest::editor::EditorWindowOpens {
                data_type: opens.data_type.to_string(),
                extension: opens.extension.to_string(),
                order: opens.order,
            })
            .collect(),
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
        context: shortcut.context.map(str::to_string),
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
        command_id: creation.command_id.map(str::to_string),
    }
}

fn tool_of(tool: &EditorToolDescriptor) -> EditorToolDeclaration {
    EditorToolDeclaration {
        engine: false,
        id: tool.id.to_string(),
        display_name: tool.display_name.to_string(),
        dimensions: strings_of(tool.dimensions),
        icon: tool.icon.to_string(),
        order: tool.order,
        component_target: tool.component_target.map(str::to_string),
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
        command_id: action.command_id.map(str::to_string),
    }
}

fn asset_preview_provider_of(provider: &EditorAssetPreviewProvider) -> AssetPreviewProviderDeclaration {
    AssetPreviewProviderDeclaration {
        id: provider.id.to_string(),
        display_name: provider.display_name.to_string(),
        extensions: strings_of(provider.extensions),
        data_types: strings_of(provider.data_types),
        order: provider.order,
    }
}

fn overlay_of(overlay: &EditorOverlayDescriptor) -> EditorOverlayDeclaration {
    EditorOverlayDeclaration {
        id: overlay.id.to_string(),
        title: overlay.title.to_string(),
        default_display: overlay.default_display,
    }
}

fn component_editor_of(editor: &EditorComponentEditor, level: DeclarationLevel) -> ComponentEditorDeclaration {
    ComponentEditorDeclaration {
        component_type: editor.component_type.to_string(),
        editor_type: editor.editor_type.to_string(),
        level,
        supports_multi_edit: editor.supports_multi_edit,
    }
}

fn processor_of(type_name: &str, order: i32) -> ManagedTypeDeclaration {
    ManagedTypeDeclaration {
        type_name: type_name.to_string(),
        order,
    }
}

fn hook_of(hook: &EditorHook) -> EditorHookDeclaration {
    EditorHookDeclaration {
        kind: hook.kind.to_string(),
        type_name: hook.type_name.to_string(),
        method: hook.method.to_string(),
        order: hook.order,
    }
}

fn gizmo_of(drawer: &EditorGizmoDrawer) -> GizmoDrawerDeclaration {
    GizmoDrawerDeclaration {
        component: drawer.component.to_string(),
        type_name: drawer.type_name.to_string(),
        method: drawer.method.to_string(),
        selected: drawer.selected,
        not_selected: drawer.not_selected,
    }
}

fn settings_page_of(page: &EditorSettingsPage) -> EditorSettingsPageDeclaration {
    EditorSettingsPageDeclaration {
        path: page.path.to_string(),
        scope: page.scope.to_string(),
        keywords: strings_of(page.keywords),
    }
}

/// Where `kind` runs among the hook kinds; an unknown kind sorts last and is
/// refused when the document is validated.
fn hook_kind_index(kind: &str) -> usize {
    EDITOR_HOOK_KINDS
        .iter()
        .position(|known| *known == kind)
        .unwrap_or(EDITOR_HOOK_KINDS.len())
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
#[path = "../tests/editor/document.rs"]
mod tests;

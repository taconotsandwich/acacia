using Acacia.Editor.Inspection;
using Acacia.Editor.Routes;

namespace Acacia.Editor;

internal sealed record EditorStartupDeclarations(
    IReadOnlyList<EditorWindowDeclaration> Windows,
    IReadOnlyList<CommandDeclaration> Commands,
    IReadOnlyList<MenuItemDeclaration> MenuItems,
    IReadOnlyList<ShortcutDeclaration> Shortcuts,
    IReadOnlyList<NodeCreationDeclaration> NodeCreations,
    IReadOnlyList<EditorToolDeclaration> Tools,
    IReadOnlyList<AssetActionDeclaration> AssetActions,
    IReadOnlyList<AssetPreviewProviderDeclaration> AssetPreviewProviders,
    IReadOnlyList<EditorOverlayDeclaration> Overlays,
    IReadOnlyList<ComponentEditorDeclaration> ComponentEditors,
    IReadOnlyList<FieldDrawerDeclaration> FieldDrawers,
    IReadOnlyList<ManagedTypeDeclaration> BuildProcessors,
    IReadOnlyList<ManagedTypeDeclaration> AssetPostprocessors,
    IReadOnlyList<EditorHookDeclaration> Hooks,
    IReadOnlyList<GizmoDrawerDeclaration> Gizmos,
    IReadOnlyList<SettingsPageDeclaration> SettingsPages,
    IReadOnlyList<GraphSchemaDeclaration> GraphSchemas,
    IReadOnlyList<GraphLiveAdapterDeclaration> GraphLiveAdapters,
    IReadOnlyList<GraphNodePreviewProviderDeclaration> GraphNodePreviewProviders,
    IReadOnlyList<string> LoadedPluginAssemblies,
    IReadOnlyList<RouteDeclaration> Routes
);

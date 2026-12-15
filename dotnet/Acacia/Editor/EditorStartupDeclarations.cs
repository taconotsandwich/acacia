using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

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
    IReadOnlyList<string> LoadedPluginAssemblies,
    IReadOnlyList<Agentic.AgenticDeclaration> AgenticTools
);

using System.Reflection;
using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Graphs;
using Acacia.Editor.Inspection;
using Acacia.Editor.Routes;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

internal static partial class EditorPluginBootstrap
{
    private static EditorStartupDeclarations CreateDeclarations(
        ManagedEditorDeclarationHost declarations,
        IReadOnlyList<Assembly> pluginAssemblies,
        IReadOnlyList<EditorHookEntry> hooks,
        IReadOnlyList<GizmoDrawerEntry> gizmos,
        IReadOnlyList<SettingsPageEntry> settingsPages,
        ComponentEditorRegistry inspectors,
        IReadOnlyList<EditorBuildProcessorEntry> buildProcessors,
        IReadOnlyList<EditorAssetPostprocessorEntry> assetPostprocessors,
        ManagedGraphExtensionHost graphs,
        IReadOnlyList<RouteDeclaration> routes
    ) =>
        new(
            EditorWindowRegistry.GetAll().Select(ToDto).ToArray(),
            declarations.Commands().Select(ToDto).ToArray(),
            declarations.MenuItems().Select(ToDto).ToArray(),
            declarations.Shortcuts().Select(ToDto).ToArray(),
            NodeCreationRegistry.GetAll().Select(ToDto).ToArray(),
            EditorToolRegistry.GetAll().Select(ToDto).ToArray(),
            AssetActionRegistry.GetAll().Select(ToDto).ToArray(),
            AssetPreviewProviderRegistry.GetAll().Select(ToDto).ToArray(),
            EditorOverlayRegistry.GetAll().Select(ToDto).ToArray(),
            inspectors.Declarations,
            inspectors.FieldDrawerDeclarations,
            buildProcessors.Select(ToTypeDto).ToArray(),
            assetPostprocessors.Select(ToTypeDto).ToArray(),
            hooks.Select(ToDto).ToArray(),
            gizmos.Select(ToDto).ToArray(),
            settingsPages.Select(page => ToDto(page.Descriptor)).ToArray(),
            graphs.SchemaDeclarations,
            graphs.LiveAdapterDeclarations,
            graphs.NodePreviewProviderDeclarations,
            pluginAssemblies
                .Select(assembly => assembly.GetName().Name ?? assembly.FullName ?? string.Empty)
                .Where(name => !string.IsNullOrWhiteSpace(name))
                .OrderBy(name => name, StringComparer.Ordinal)
                .ToArray(),
            routes
        );

    private static EditorWindowDeclaration ToDto(EditorWindowDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.DisplayName,
            descriptor.Category,
            descriptor.DefaultDockArea.ToString(),
            descriptor.Instances.ToString(),
            descriptor.Opens ?? []
        );

    private static CommandDeclaration ToDto(CommandDescriptor descriptor) =>
        new(descriptor.Id, descriptor.DisplayName, descriptor.Category, descriptor.Description);

    private static MenuItemDeclaration ToDto(MenuItemDescriptor descriptor) =>
        new(descriptor.Path, descriptor.CommandId, descriptor.Order);

    private static ShortcutDeclaration ToDto(ShortcutBinding shortcut) =>
        new(shortcut.CommandId, shortcut.Shortcut, shortcut.Context);

    private static NodeCreationDeclaration ToDto(NodeCreationDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.MenuPath,
            descriptor.DisplayName,
            DimensionKey(descriptor.Dimension),
            descriptor.Components.Select(ToDto).ToArray(),
            descriptor.Icon,
            descriptor.Order,
            PlacementKey(descriptor),
            descriptor.CommandId
        );

    private static EditorToolDeclaration ToDto(EditorToolDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.DisplayName,
            TargetDimensionsKey(descriptor.Dimensions),
            descriptor.Icon,
            descriptor.Order,
            descriptor.ComponentTarget?.StableId,
            descriptor.Engine
        );

    private static AssetActionDeclaration ToDto(AssetActionDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.MenuPath,
            descriptor.DisplayName,
            descriptor.Extensions,
            descriptor.Icon,
            descriptor.Order,
            descriptor.CommandId
        );

    private static AssetPreviewProviderDeclaration ToDto(AssetPreviewProviderDescriptor descriptor) =>
        new(descriptor.Id, descriptor.DisplayName, descriptor.Extensions, descriptor.DataTypes ?? [], descriptor.Order);

    private static EditorOverlayDeclaration ToDto(EditorOverlayDescriptor descriptor) =>
        new(descriptor.Id, descriptor.DisplayName, descriptor.DefaultDisplay);

    private static ComponentTypeDeclaration ToDto(ComponentTypeRef component) =>
        new(component.StableId, component.DisplayName);

    private static ManagedTypeDeclaration ToTypeDto(EditorBuildProcessorEntry entry) =>
        new(entry.ProcessorType.FullName ?? entry.ProcessorType.Name, entry.Order);

    private static ManagedTypeDeclaration ToTypeDto(EditorAssetPostprocessorEntry entry) =>
        new(entry.PostprocessorType.FullName ?? entry.PostprocessorType.Name, entry.Order);

    private static EditorHookDeclaration ToDto(EditorHookEntry hook) =>
        new(JsonNamingPolicy.CamelCase.ConvertName(hook.Hook.ToString()), hook.TypeName, hook.MethodName, hook.Order);

    private static GizmoDrawerDeclaration ToDto(GizmoDrawerEntry drawer) =>
        new(
            drawer.Component,
            drawer.TypeName,
            drawer.MethodName,
            drawer.Type.HasFlag(GizmoType.Selected),
            drawer.Type.HasFlag(GizmoType.NotSelected)
        );

    private static SettingsPageDeclaration ToDto(SettingsPageDescriptor descriptor) =>
        new(descriptor.Path, JsonNamingPolicy.CamelCase.ConvertName(descriptor.Scope.ToString()), descriptor.Keywords);

    private static string DimensionKey(NodeDimension dimension) =>
        dimension switch
        {
            NodeDimension.General => "general",
            NodeDimension.D2 => "2d",
            NodeDimension.D3 => "3d",
            _ => throw new ArgumentOutOfRangeException(nameof(dimension), dimension, "unknown node dimension"),
        };

    private static string PlacementKey(NodeCreationDescriptor descriptor) =>
        descriptor.PlaceInView ? "transform" + DimensionKey(descriptor.Dimension) : "none";

    private static IReadOnlyList<string> TargetDimensionsKey(EditorTargetDimensions dimensions)
    {
        var values = new List<string>();
        if (dimensions.HasFlag(EditorTargetDimensions.General))
        {
            values.Add("general");
        }

        if (dimensions.HasFlag(EditorTargetDimensions.D2))
        {
            values.Add("2d");
        }

        if (dimensions.HasFlag(EditorTargetDimensions.D3))
        {
            values.Add("3d");
        }

        return values;
    }
}

using System.Reflection;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    private static EditorStartupDeclarations CreateDeclarations(
        IReadOnlyList<Assembly> pluginAssemblies,
        IReadOnlyList<EditorHookEntry> hooks,
        IReadOnlyList<GizmoDrawerEntry> gizmos,
        IReadOnlyList<SettingsPageEntry> settingsPages,
        ComponentEditorRegistry inspectors,
        IReadOnlyList<Type> buildProcessors,
        IReadOnlyList<Type> assetPostprocessors,
        IReadOnlyList<Agentic.AgenticDeclaration> agenticTools) =>
        new(
            EditorWindowRegistry.GetRegisteredWindows().Select(ToDto).ToArray(),
            EditorCommands.GetRegisteredCommands().Select(ToDto).ToArray(),
            EditorCommands.GetRegisteredMenuItems().Select(ToDto).ToArray(),
            EditorCommands.GetRegisteredShortcuts().Select(ToDto).ToArray(),
            EditorCreateMenu.GetNodeEntries().Select(ToDto).ToArray(),
            EditorTools.GetRegisteredTools().Select(ToDto).ToArray(),
            AssetActionRegistry.GetRegisteredActions().Select(ToDto).ToArray(),
            AssetPreviewProviderRegistry.GetRegisteredProviders().Select(ToDto).ToArray(),
            EditorOverlayRegistry.GetRegisteredOverlays().Select(ToDto).ToArray(),
            inspectors.Declarations,
            inspectors.FieldDrawerDeclarations,
            buildProcessors.Select(ToTypeDto).ToArray(),
            assetPostprocessors.Select(ToTypeDto).ToArray(),
            hooks.Select(ToDto).ToArray(),
            gizmos.Select(ToDto).ToArray(),
            settingsPages.Select(page => ToDto(page.Descriptor)).ToArray(),
            pluginAssemblies.Select(assembly => assembly.GetName().Name ?? assembly.FullName ?? string.Empty)
                .Where(name => !string.IsNullOrWhiteSpace(name))
                .OrderBy(name => name, StringComparer.Ordinal)
                .ToArray(), agenticTools);

    private static EditorWindowDeclaration ToDto(EditorWindowDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.Title,
            descriptor.Category,
            descriptor.DefaultDockArea.ToString(),
            descriptor.Instances.ToString(),
            descriptor.Opens ?? []);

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
            descriptor.IconId,
            descriptor.Order,
            PlacementKey(descriptor.Placement),
            descriptor.CommandId);

    private static EditorToolDeclaration ToDto(EditorToolDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.DisplayName,
            TargetDimensionsKey(descriptor.Dimensions),
            descriptor.Icon,
            descriptor.Order,
            descriptor.ComponentTarget,
            descriptor.Engine);

    private static AssetActionDeclaration ToDto(AssetActionDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.MenuPath,
            descriptor.DisplayName,
            descriptor.Extensions,
            descriptor.IconId,
            descriptor.Order,
            descriptor.CommandId);

    private static AssetPreviewProviderDeclaration ToDto(AssetPreviewProviderDescriptor descriptor) =>
        new(descriptor.Id, descriptor.DisplayName, descriptor.Extensions, descriptor.DataTypes ?? [], descriptor.Order);

    private static EditorOverlayDeclaration ToDto(EditorOverlayDescriptor descriptor) =>
        new(descriptor.Id, descriptor.Title, descriptor.DefaultDisplay);

    private static ComponentTypeDeclaration ToDto(ComponentTypeRef component) =>
        new(component.StableId, component.DisplayName);

    private static ManagedTypeDeclaration ToTypeDto(Type type) =>
        new(type.FullName ?? type.Name);

    private static EditorHookDeclaration ToDto(EditorHookEntry hook) =>
        new(JsonNamingPolicy.CamelCase.ConvertName(hook.Hook.ToString()), hook.TypeName, hook.MethodName, hook.Order);

    private static GizmoDrawerDeclaration ToDto(GizmoDrawerEntry drawer) =>
        new(
            drawer.Component,
            drawer.TypeName,
            drawer.MethodName,
            drawer.Type.HasFlag(GizmoType.Selected),
            drawer.Type.HasFlag(GizmoType.NotSelected));

    private static SettingsPageDeclaration ToDto(SettingsPageDescriptor descriptor) =>
        new(
            descriptor.Path,
            JsonNamingPolicy.CamelCase.ConvertName(descriptor.Scope.ToString()),
            descriptor.Keywords);

    private static string DimensionKey(NodeDimension dimension) => dimension switch
    {
        NodeDimension.General => "general",
        NodeDimension.D2 => "2d",
        NodeDimension.D3 => "3d",
        _ => throw new ArgumentOutOfRangeException(nameof(dimension), dimension, "unknown node dimension"),
    };

    private static string PlacementKey(NodeCreationPlacement placement) => placement switch
    {
        NodeCreationPlacement.None => "none",
        NodeCreationPlacement.Transform2D => "transform2d",
        NodeCreationPlacement.Transform3D => "transform3d",
        _ => throw new ArgumentOutOfRangeException(nameof(placement), placement, "unknown placement"),
    };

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

/// <summary>
/// The editor assemblies a startup session loads after Acacia.Editor: the
/// configured plugin packages, then the open project's script assembly; and
/// the engine packages the project enables, whose editor surfaces it shows.
/// </summary>
internal sealed record EditorPluginPaths(
    IReadOnlyList<string> Packages,
    string? Project,
    IReadOnlyList<string> EnginePackages,
    EditorWindowStateLocation? State = null)
{
    public static EditorPluginPaths None { get; } = new(Array.Empty<string>(), null, Array.Empty<string>());

    public IReadOnlyList<string> All => Project is null ? Packages : [.. Packages, Project];
}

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
    IReadOnlyList<Agentic.AgenticDeclaration> AgenticTools);

internal sealed record EditorWindowDeclaration(
    string Id,
    string Title,
    string Category,
    string DefaultDockArea,
    string Instances,
    IReadOnlyList<EditorWindowOpens> Opens);

internal sealed record CommandDeclaration(
    string Id,
    string DisplayName,
    string Category,
    string Description);

internal sealed record MenuItemDeclaration(
    string Path,
    string CommandId,
    int Order);

internal sealed record ShortcutDeclaration(
    string CommandId,
    string Shortcut,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? Context);

internal sealed record NodeCreationDeclaration(
    string Id,
    string MenuPath,
    string DisplayName,
    string Dimension,
    IReadOnlyList<ComponentTypeDeclaration> Components,
    string IconId,
    int Order,
    string Placement,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? CommandId);

internal sealed record EditorToolDeclaration(
    string Id,
    string DisplayName,
    IReadOnlyList<string> Dimensions,
    string Icon,
    int Order,
    [property: System.Text.Json.Serialization.JsonIgnore(
        Condition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull)]
    string? ComponentTarget,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingDefault)] bool Engine);

internal sealed record AssetActionDeclaration(
    string Id,
    string MenuPath,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    string IconId,
    int Order,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? CommandId);

internal sealed record AssetPreviewProviderDeclaration(
    string Id,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    IReadOnlyList<string> DataTypes,
    int Order);

/// <summary>An asset preview operation as the native editor sends it.</summary>
internal sealed record AssetPreviewCall(string Operation, AssetPreviewCallArguments Arguments);

internal sealed record AssetPreviewCallArguments(
    string Provider,
    ulong Request,
    string? Project = null,
    AssetPreviewAsset? Asset = null);

/// <summary>A provider's answer as the native editor reads it, or why it has none.</summary>
internal sealed record AssetPreviewReply(
    ulong? Request = null,
    string? Status = null,
    string? Detail = null,
    string? Message = null,
    string? Error = null)
{
    internal static AssetPreviewReply Of(AssetPreviewAnswer answer) => new(
        answer.Request,
        answer.State == AssetPreviewState.Ready ? "ready" : "pending",
        answer.Detail,
        answer.Message);
}

internal sealed record EditorOverlayDeclaration(
    string Id,
    string Title,
    bool DefaultDisplay);

internal sealed record ComponentTypeDeclaration(
    string StableId,
    string DisplayName);

internal sealed record ManagedTypeDeclaration(string TypeName);

internal sealed record EditorHookDeclaration(
    string Kind,
    string TypeName,
    string Method,
    int Order);

internal sealed record GizmoDrawerDeclaration(
    string Component,
    string TypeName,
    string Method,
    bool Selected,
    bool NotSelected);

internal sealed record SettingsPageDeclaration(
    string Path,
    string Scope,
    IReadOnlyList<string> Keywords);

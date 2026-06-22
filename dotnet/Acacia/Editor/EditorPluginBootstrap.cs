using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

/// <summary>CoreCLR entry point used by the native editor shell to load managed editor declarations at startup.</summary>
public static class EditorPluginBootstrap
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
    };

    private static System.Runtime.InteropServices.GCHandle resultHandle;

    [UnmanagedCallersOnly(EntryPoint = nameof(LoadStartupDeclarations))]
    public static unsafe int LoadStartupDeclarations(
        byte* pluginPathsJsonPtr,
        int pluginPathsJsonLen,
        byte** resultJsonPtr,
        int* resultJsonLen)
    {
        if (resultJsonPtr is null || resultJsonLen is null)
        {
            return -1;
        }

        *resultJsonPtr = null;
        *resultJsonLen = 0;
        FreeResultHandle();

        try
        {
            Environment.SetEnvironmentVariable("ACACIA_EDITOR_PLUGIN_LOAD_ERROR", null);
            var pluginPaths = DecodePluginPaths(pluginPathsJsonPtr, pluginPathsJsonLen);
            var snapshot = BuildStartupDeclarations(pluginPaths);
            var json = JsonSerializer.Serialize(snapshot, JsonOptions);
            var bytes = Encoding.UTF8.GetBytes(json);
            resultHandle = System.Runtime.InteropServices.GCHandle.Alloc(
                bytes,
                System.Runtime.InteropServices.GCHandleType.Pinned);
            *resultJsonPtr = (byte*)resultHandle.AddrOfPinnedObject();
            *resultJsonLen = bytes.Length;
            return 0;
        }
        catch (Exception ex)
        {
            var message = ex.ToString();
            Environment.SetEnvironmentVariable("ACACIA_EDITOR_PLUGIN_LOAD_ERROR", message);
            Console.Error.WriteLine("Acacia editor plugin bootstrap failed: " + message);
            return -2;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = nameof(FreeStartupDeclarations))]
    public static void FreeStartupDeclarations()
    {
        FreeResultHandle();
    }

    internal static EditorStartupDeclarations LoadStartupDeclarationsForTesting(
        IReadOnlyList<string> pluginPaths) =>
        BuildStartupDeclarations(pluginPaths);

    private static EditorStartupDeclarations BuildStartupDeclarations(IReadOnlyList<string> pluginPaths)
    {
        using var bridge = EditorApi.InstallBridge(
            new EditorHostBridge(new NativeEditorHost(new BootstrapTransport())));

        BuiltinEditorDeclarations.RegisterDefaults();

        var pluginAssemblies = LoadPluginAssemblies(pluginPaths);
        var context = new EditorPluginContext();
        foreach (var pluginType in DiscoverPluginTypes(pluginAssemblies))
        {
            var plugin = CreatePlugin(pluginType);
            plugin.OnEnable(context);
        }

        return new EditorStartupDeclarations(
            EditorWindowRegistry.GetRegisteredWindows().Select(ToDto).ToArray(),
            EditorCommands.GetRegisteredCommands().Select(ToDto).ToArray(),
            EditorCommands.GetRegisteredMenuItems().Select(ToDto).ToArray(),
            EditorCommands.GetRegisteredShortcuts().Select(ToDto).ToArray(),
            EditorCreateMenu.GetNodeEntries().Select(ToDto).ToArray(),
            EditorTools.GetRegisteredTools().Select(ToDto).ToArray(),
            AssetActionRegistry.GetRegisteredActions().Select(ToDto).ToArray(),
            AssetPreviewProviderRegistry.GetRegisteredProviders().Select(ToDto).ToArray(),
            EditorOverlayRegistry.GetRegisteredOverlays().Select(ToDto).ToArray(),
            InspectorEditorRegistry.GetRegisteredEditors().Select(ToDto).ToArray(),
            pluginAssemblies.Select(assembly => assembly.GetName().Name ?? assembly.FullName ?? string.Empty)
                .Where(name => !string.IsNullOrWhiteSpace(name))
                .OrderBy(name => name, StringComparer.Ordinal)
                .ToArray());
    }

    private static unsafe IReadOnlyList<string> DecodePluginPaths(byte* pluginPathsJsonPtr, int pluginPathsJsonLen)
    {
        if (pluginPathsJsonPtr is null || pluginPathsJsonLen <= 0)
        {
            return Array.Empty<string>();
        }

        var json = Encoding.UTF8.GetString(pluginPathsJsonPtr, pluginPathsJsonLen);
        return JsonSerializer.Deserialize<string[]>(json, JsonOptions) ?? Array.Empty<string>();
    }

    private static IReadOnlyList<Assembly> LoadPluginAssemblies(IReadOnlyList<string> pluginPaths)
    {
        var assemblies = new List<Assembly> { typeof(EditorPlugin).Assembly };
        foreach (var path in pluginPaths)
        {
            if (string.IsNullOrWhiteSpace(path))
            {
                throw new InvalidOperationException("Editor plugin assembly path cannot be empty.");
            }

            var fullPath = Path.GetFullPath(path);
            if (!File.Exists(fullPath))
            {
                throw new FileNotFoundException("Editor plugin assembly was not found.", fullPath);
            }

            assemblies.Add(Assembly.LoadFrom(fullPath));
        }

        return assemblies;
    }

    private static IEnumerable<Type> DiscoverPluginTypes(IReadOnlyList<Assembly> assemblies)
    {
        foreach (var assembly in assemblies)
        {
            foreach (var type in LoadTypes(assembly))
            {
                if (type is { IsAbstract: false }
                    && typeof(EditorPlugin).IsAssignableFrom(type)
                    && type != typeof(EditorPlugin))
                {
                    yield return type;
                }
            }
        }
    }

    private static IEnumerable<Type> LoadTypes(Assembly assembly)
    {
        try
        {
            return assembly.GetTypes();
        }
        catch (ReflectionTypeLoadException ex)
        {
            var loaderErrors = ex.LoaderExceptions
                .Where(error => error is not null)
                .Select(error => error!.Message)
                .ToArray();
            throw new InvalidOperationException(
                $"Editor plugin assembly '{assembly.FullName}' could not be inspected: {string.Join("; ", loaderErrors)}",
                ex);
        }
    }

    private static EditorPlugin CreatePlugin(Type pluginType)
    {
        var plugin = Activator.CreateInstance(pluginType) as EditorPlugin;
        if (plugin is null)
        {
            throw new InvalidOperationException(
                $"Editor plugin '{pluginType.FullName}' must have a public parameterless constructor.");
        }

        return plugin;
    }

    private static EditorWindowDeclaration ToDto(EditorWindowDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.Title,
            descriptor.Category,
            descriptor.DefaultDockArea.ToString());

    private static CommandDeclaration ToDto(CommandDescriptor descriptor) =>
        new(descriptor.Id, descriptor.DisplayName, descriptor.Category, descriptor.Description);

    private static MenuItemDeclaration ToDto(MenuItemDescriptor descriptor) =>
        new(descriptor.Path, descriptor.CommandId, descriptor.Order);

    private static ShortcutDeclaration ToDto(ShortcutBinding shortcut) =>
        new(shortcut.CommandId, shortcut.Shortcut);

    private static NodeCreationDeclaration ToDto(NodeCreationDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.MenuPath,
            descriptor.DisplayName,
            DimensionKey(descriptor.Dimension),
            descriptor.Components.Select(ToDto).ToArray(),
            descriptor.IconId,
            descriptor.Order,
            PlacementKey(descriptor.Placement));

    private static EditorToolDeclaration ToDto(EditorToolDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.DisplayName,
            descriptor.Tool.ToString(),
            TargetDimensionsKey(descriptor.Dimensions),
            descriptor.IconId,
            descriptor.Order);

    private static AssetActionDeclaration ToDto(AssetActionDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.MenuPath,
            descriptor.DisplayName,
            descriptor.Extensions,
            descriptor.IconId,
            descriptor.Order);

    private static AssetPreviewProviderDeclaration ToDto(AssetPreviewProviderDescriptor descriptor) =>
        new(descriptor.Id, descriptor.DisplayName, descriptor.Extensions, descriptor.Order);

    private static EditorOverlayDeclaration ToDto(EditorOverlayDescriptor descriptor) =>
        new(descriptor.Id, descriptor.Title, descriptor.Mode.ToString(), descriptor.Order);

    private static InspectorEditorDeclaration ToDto(InspectorEditorDescriptor descriptor) =>
        new(descriptor.Id, ToDto(descriptor.ComponentType), descriptor.DisplayName, descriptor.Priority);

    private static ComponentTypeDeclaration ToDto(ComponentTypeRef component) =>
        new(component.StableId, component.DisplayName);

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

    private static void FreeResultHandle()
    {
        if (resultHandle.IsAllocated)
        {
            resultHandle.Free();
        }
    }

    private sealed class BootstrapTransport : IEditorHostTransport
    {
        public string Dispatch(string requestJson) =>
            """
            {"value":null,"error":{"kind":"MissingRoute","message":"Managed editor startup has no native route for this declaration-time API."},"message":"","refresh_hints":[]}
            """;
    }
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
    IReadOnlyList<InspectorEditorDeclaration> InspectorEditors,
    IReadOnlyList<string> LoadedPluginAssemblies);

internal sealed record EditorWindowDeclaration(
    string Id,
    string Title,
    string Category,
    string DefaultDockArea);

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
    string Shortcut);

internal sealed record NodeCreationDeclaration(
    string Id,
    string MenuPath,
    string DisplayName,
    string Dimension,
    IReadOnlyList<ComponentTypeDeclaration> Components,
    string IconId,
    int Order,
    string Placement);

internal sealed record EditorToolDeclaration(
    string Id,
    string DisplayName,
    string Tool,
    IReadOnlyList<string> Dimensions,
    string IconId,
    int Order);

internal sealed record AssetActionDeclaration(
    string Id,
    string MenuPath,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    string IconId,
    int Order);

internal sealed record AssetPreviewProviderDeclaration(
    string Id,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    int Order);

internal sealed record EditorOverlayDeclaration(
    string Id,
    string Title,
    string Mode,
    int Order);

internal sealed record InspectorEditorDeclaration(
    string Id,
    ComponentTypeDeclaration ComponentType,
    string DisplayName,
    int Priority);

internal sealed record ComponentTypeDeclaration(
    string StableId,
    string DisplayName);

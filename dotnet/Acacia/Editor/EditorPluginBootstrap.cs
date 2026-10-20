using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Inspection;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

/// <summary>CoreCLR entry point used by the native editor shell to load managed editor declarations at startup.</summary>
public static partial class EditorPluginBootstrap
{
    private static readonly object StartupGate = new();
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
    };

    private static System.Runtime.InteropServices.GCHandle resultHandle;
    private static System.Runtime.InteropServices.GCHandle buildFailuresHandle;
    private static System.Runtime.InteropServices.GCHandle assetFailuresHandle;
    private static EditorPluginStartupSession? startupSession;
    private static EditorPluginStartupSession? pendingSession;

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
            startupError = null;
            var pluginPaths = DecodePluginPaths(pluginPathsJsonPtr, pluginPathsJsonLen);
            WriteResult(PrepareStartupSession(pluginPaths), resultJsonPtr, resultJsonLen);
            return 0;
        }
        catch (Exception ex)
        {
            var message = ex.ToString();
            startupError = Encoding.UTF8.GetBytes(message);
            Console.Error.WriteLine("Acacia editor plugin bootstrap failed: " + message);
            return -2;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = nameof(FreeStartupDeclarations))]
    public static void FreeStartupDeclarations()
    {
        lock (StartupGate)
        {
            FreeResultHandle();
            pendingSession?.Dispose();
            pendingSession = null;
        }
    }

    /// <summary>
    /// Retire the running session and start the prepared one, in the reload
    /// order: the old session's unload side, then the new one's load side.
    /// The result is the new session's full declaration document, with what
    /// its <c>[OnCodeInitializing]</c> hooks registered.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(CommitStartupDeclarations))]
    public static unsafe int CommitStartupDeclarations(byte** resultJsonPtr, int* resultJsonLen)
    {
        if (resultJsonPtr is null || resultJsonLen is null)
        {
            return -1;
        }

        *resultJsonPtr = null;
        *resultJsonLen = 0;
        try
        {
            startupError = null;
            lock (StartupGate)
            {
                if (pendingSession is null)
                {
                    return -1;
                }

                var next = pendingSession;
                pendingSession = null;
                FreeResultHandle();
                var previous = startupSession;
                startupSession = null;
                var windows = previous?.Stop() ?? Array.Empty<EditorWindowState>();
                startupSession = next;
                next.Start(windows);
                WatchUnload(previous, EditorReports.Warn);
                WriteResult(next.Declarations, resultJsonPtr, resultJsonLen);
            }

            return 0;
        }
        catch (Exception ex)
        {
            var message = ex.ToString();
            startupError = Encoding.UTF8.GetBytes(message);
            Console.Error.WriteLine("Acacia editor plugin commit failed: " + message);
            return -2;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = nameof(ExecuteStartupCommand))]
    public static unsafe int ExecuteStartupCommand(byte* commandIdPtr, int commandIdLen) =>
        InvokeStartupString(commandIdPtr, commandIdLen, commandId => EditorCommands.Execute(commandId));

    [UnmanagedCallersOnly(EntryPoint = nameof(OpenStartupWindow))]
    public static unsafe int OpenStartupWindow(byte* windowIdPtr, int windowIdLen) =>
        InvokeStartupString(windowIdPtr, windowIdLen, windowId => startupSession!.Windows.OpenById(windowId));

    [UnmanagedCallersOnly(EntryPoint = nameof(CloseStartupWindow))]
    public static unsafe int CloseStartupWindow(byte* windowIdPtr, int windowIdLen) =>
        InvokeStartupString(windowIdPtr, windowIdLen, windowId => EditorWindowRegistry.Close(windowId));

    [UnmanagedCallersOnly(EntryPoint = nameof(PresentStartupWindows))]
    public static unsafe int PresentStartupWindows(byte* jsonPtr, int jsonLen) =>
        InvokeStartupString(jsonPtr, jsonLen, json => startupSession!.Windows.Present(
            JsonSerializer.Deserialize<Dictionary<string, ulong>>(json, JsonOptions)
                ?? throw new ArgumentException("Window canvases must be an object.")));

    [UnmanagedCallersOnly(EntryPoint = nameof(OpenStartupViewport))]
    public static unsafe int OpenStartupViewport(byte* viewportIdPtr, int viewportIdLen) =>
        InvokeStartupString(viewportIdPtr, viewportIdLen, viewportId => startupSession!.Overlays.OpenViewport(viewportId));

    [UnmanagedCallersOnly(EntryPoint = nameof(CloseStartupViewport))]
    public static unsafe int CloseStartupViewport(byte* viewportIdPtr, int viewportIdLen) =>
        InvokeStartupString(viewportIdPtr, viewportIdLen, viewportId => startupSession!.Overlays.CloseViewport(viewportId));

    [UnmanagedCallersOnly(EntryPoint = nameof(RunStartupHooks))]
    public static unsafe int RunStartupHooks(byte* hookPtr, int hookLen) =>
        WithStartupSession(hookPtr, hookLen, (session, hook) =>
            session.RunPlayModeHooks(Enum.Parse<EditorHook>(hook, ignoreCase: true)));

    [UnmanagedCallersOnly(EntryPoint = nameof(RaiseStartupEvent))]
    public static unsafe int RaiseStartupEvent(byte* eventJsonPtr, int eventJsonLen) =>
        WithStartupSession(eventJsonPtr, eventJsonLen, (session, eventJson) => session.RaiseEvent(eventJson));

    /// <summary>
    /// Run one stage of the loaded session's build processors and write the
    /// ones that threw as a JSON array. The buffer stays pinned for the
    /// native caller until the next call.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(RunStartupBuildProcessors))]
    public static unsafe int RunStartupBuildProcessors(
        byte* stageJsonPtr,
        int stageJsonLen,
        byte** resultJsonPtr,
        int* resultJsonLen)
    {
        IReadOnlyList<string> failures = Array.Empty<string>();
        var code = WithStartupSession(
            stageJsonPtr,
            stageJsonLen,
            (session, stageJson) => failures = session.RunBuildProcessors(stageJson));
        if (code == 0)
        {
            PinStrings(ref buildFailuresHandle, failures, resultJsonPtr, resultJsonLen);
        }

        return code;
    }

    /// <summary>
    /// Run the loaded session's asset postprocessors with the changes of one
    /// import and write the ones that threw as a JSON array. The buffer stays
    /// pinned for the native caller until the next call.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(RunStartupAssetPostprocessors))]
    public static unsafe int RunStartupAssetPostprocessors(
        byte* changesJsonPtr,
        int changesJsonLen,
        byte** resultJsonPtr,
        int* resultJsonLen)
    {
        IReadOnlyList<string> failures = Array.Empty<string>();
        var code = WithStartupSession(
            changesJsonPtr,
            changesJsonLen,
            (session, changesJson) => failures = session.RunAssetPostprocessors(changesJson));
        if (code == 0)
        {
            PinStrings(ref assetFailuresHandle, failures, resultJsonPtr, resultJsonLen);
        }

        return code;
    }

    [UnmanagedCallersOnly(EntryPoint = nameof(ShutdownStartupSession))]
    public static void ShutdownStartupSession()
    {
        lock (StartupGate)
        {
            pendingSession?.Dispose();
            pendingSession = null;
            startupSession?.Dispose();
            startupSession = null;
        }
    }

    internal static EditorStartupDeclarations LoadStartupDeclarationsForTesting(
        IReadOnlyList<string> pluginPaths,
        string? projectPath = null)
    {
        using var session = CreateStartupSessionForTesting(pluginPaths, projectPath);
        return session.Declarations;
    }

    internal static EditorPluginStartupSession CreateStartupSessionForTesting(
        IReadOnlyList<string> pluginPaths,
        string? projectPath = null)
    {
        var session = EditorPluginStartupSession.Create(new EditorPluginPaths(pluginPaths, projectPath));
        session.Start(Array.Empty<EditorWindowState>());
        return session;
    }

    /// <summary>Reload <paramref name="current"/> as a commit does, without the native host.</summary>
    internal static EditorPluginStartupSession ReloadForTesting(
        EditorPluginStartupSession current,
        IReadOnlyList<string> pluginPaths,
        string? projectPath = null)
    {
        var next = EditorPluginStartupSession.Create(new EditorPluginPaths(pluginPaths, projectPath));
        next.Start(current.Stop());
        return next;
    }

    /// <summary>Reload as a commit does, and watch the old code unload as a commit does.</summary>
    internal static EditorPluginStartupSession ReloadForTesting(
        EditorPluginStartupSession current,
        IReadOnlyList<string> pluginPaths,
        Action<string> warn,
        out Task unloadWatch)
    {
        var next = ReloadForTesting(current, pluginPaths);
        unloadWatch = WatchUnload(current, warn);
        return next;
    }

    // The reload replaced `previous`; warn if its code stays loaded.
    private static Task WatchUnload(EditorPluginStartupSession? previous, Action<string> warn) =>
        previous?.UnloadedContext is { } unloaded
            ? EditorCodeUnloadWatch.Watch(unloaded, warn)
            : Task.CompletedTask;

    private static EditorStartupDeclarations PrepareStartupSession(EditorPluginPaths pluginPaths)
    {
        lock (StartupGate)
        {
            pendingSession?.Dispose();
            pendingSession = null;
            pendingSession = EditorPluginStartupSession.Create(pluginPaths);
            return pendingSession.Declarations;
        }
    }

    private static unsafe int InvokeStartupString(
        byte* valuePtr,
        int valueLen,
        Action<string> callback) =>
        WithStartupSession(valuePtr, valueLen, (session, value) => session.Invoke(() => callback(value)));

    private static unsafe int WithStartupSession(
        byte* valuePtr,
        int valueLen,
        Action<EditorPluginStartupSession, string> callback)
    {
        try
        {
            startupError = null;
            var value = DecodeString(valuePtr, valueLen);
            lock (StartupGate)
            {
                if (startupSession is null)
                {
                    throw new InvalidOperationException("No managed editor startup session is loaded.");
                }

                callback(startupSession, value);
            }

            return 0;
        }
        catch (Exception ex)
        {
            var message = ex.ToString();
            startupError = Encoding.UTF8.GetBytes(message);
            Console.Error.WriteLine("Acacia editor plugin invocation failed: " + message);
            return -2;
        }
    }

    private static EditorStartupDeclarations CreateDeclarations(
        IReadOnlyList<Assembly> pluginAssemblies,
        IReadOnlyList<EditorHookEntry> hooks,
        IReadOnlyList<GizmoDrawerEntry> gizmos,
        IReadOnlyList<SettingsPageEntry> settingsPages,
        IReadOnlyList<ComponentEditorDeclaration> componentEditors,
        IReadOnlyList<Type> buildProcessors,
        IReadOnlyList<Type> assetPostprocessors) =>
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
            componentEditors,
            buildProcessors.Select(ToTypeDto).ToArray(),
            assetPostprocessors.Select(ToTypeDto).ToArray(),
            hooks.Select(ToDto).ToArray(),
            gizmos.Select(ToDto).ToArray(),
            settingsPages.Select(page => ToDto(page.Descriptor)).ToArray(),
            pluginAssemblies.Select(assembly => assembly.GetName().Name ?? assembly.FullName ?? string.Empty)
                .Where(name => !string.IsNullOrWhiteSpace(name))
                .OrderBy(name => name, StringComparer.Ordinal)
                .ToArray());

    private static unsafe EditorPluginPaths DecodePluginPaths(byte* pluginPathsJsonPtr, int pluginPathsJsonLen)
    {
        if (pluginPathsJsonPtr is null || pluginPathsJsonLen <= 0)
        {
            return EditorPluginPaths.None;
        }

        var json = DecodeString(pluginPathsJsonPtr, pluginPathsJsonLen);
        return JsonSerializer.Deserialize<EditorPluginPaths>(json, JsonOptions) ?? EditorPluginPaths.None;
    }

    private static unsafe string DecodeString(byte* valuePtr, int valueLen)
    {
        if (valuePtr is null || valueLen < 0)
        {
            throw new ArgumentException("Managed editor bootstrap received an invalid UTF-8 buffer.");
        }

        return Encoding.UTF8.GetString(valuePtr, valueLen);
    }

    private static EditorWindowDeclaration ToDto(EditorWindowDescriptor descriptor) =>
        new(
            descriptor.Id,
            descriptor.Title,
            descriptor.Category,
            descriptor.DefaultDockArea.ToString(),
            descriptor.Instances.ToString());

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
            descriptor.ComponentTarget);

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
        new(descriptor.Id, descriptor.DisplayName, descriptor.Extensions, descriptor.Order);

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

    private static void FreeResultHandle()
    {
        if (resultHandle.IsAllocated)
        {
            resultHandle.Free();
        }
    }

    // The document stays pinned for the native caller until the next load,
    // commit or free.
    private static unsafe void WriteResult(
        EditorStartupDeclarations declarations,
        byte** resultJsonPtr,
        int* resultJsonLen)
    {
        var bytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(declarations, JsonOptions));
        resultHandle = System.Runtime.InteropServices.GCHandle.Alloc(
            bytes,
            System.Runtime.InteropServices.GCHandleType.Pinned);
        *resultJsonPtr = (byte*)resultHandle.AddrOfPinnedObject();
        *resultJsonLen = bytes.Length;
    }

    // Write `strings` as a JSON array pinned in `handle`, which keeps it for
    // the native caller until the next call of its kind.
    private static unsafe void PinStrings(
        ref System.Runtime.InteropServices.GCHandle handle,
        IReadOnlyList<string> strings,
        byte** resultJsonPtr,
        int* resultJsonLen)
    {
        if (handle.IsAllocated)
        {
            handle.Free();
        }

        var bytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(strings, JsonOptions));
        handle = System.Runtime.InteropServices.GCHandle.Alloc(
            bytes,
            System.Runtime.InteropServices.GCHandleType.Pinned);
        *resultJsonPtr = (byte*)handle.AddrOfPinnedObject();
        *resultJsonLen = bytes.Length;
    }

}

/// <summary>
/// The editor assemblies a startup session loads after Acacia.Editor: the
/// configured plugin packages, then the open project's script assembly.
/// </summary>
internal sealed record EditorPluginPaths(IReadOnlyList<string> Packages, string? Project)
{
    public static EditorPluginPaths None { get; } = new(Array.Empty<string>(), null);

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
    IReadOnlyList<ManagedTypeDeclaration> BuildProcessors,
    IReadOnlyList<ManagedTypeDeclaration> AssetPostprocessors,
    IReadOnlyList<EditorHookDeclaration> Hooks,
    IReadOnlyList<GizmoDrawerDeclaration> Gizmos,
    IReadOnlyList<SettingsPageDeclaration> SettingsPages,
    IReadOnlyList<string> LoadedPluginAssemblies);

internal sealed record EditorWindowDeclaration(
    string Id,
    string Title,
    string Category,
    string DefaultDockArea,
    string Instances);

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
    string? ComponentTarget);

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
    int Order);

internal sealed record EditorOverlayDeclaration(
    string Id,
    string Title,
    bool DefaultDisplay);

/// <summary>The <c>ComponentEditor&lt;T&gt;</c> a session uses for one component type, by descriptor key.</summary>
internal sealed record ComponentEditorDeclaration(
    string ComponentType,
    string EditorType);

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

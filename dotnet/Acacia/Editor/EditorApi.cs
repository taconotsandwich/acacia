using System.Numerics;
using System.Diagnostics;
using System.Threading;
using Acacia.Engine;

namespace Acacia.Editor;

/// <summary>Thrown when an editor-only API is called without the editor bridge installed.</summary>
public sealed class EditorBridgeUnavailableException : InvalidOperationException
{
    public EditorBridgeUnavailableException()
        : base("Acacia.Editor is a design-time API. The editor bridge has not been installed for this process.")
    {
    }

    public EditorBridgeUnavailableException(string message)
        : base(message)
    {
    }
}

internal static class EditorApi
{
    private static readonly AsyncLocal<IEditorBridge?> InstalledBridge = new();

    internal static T NotReady<T>() => Invoke<T>(CurrentApiName());

    internal static T NotReady<T>(params EditorApiArgument[] arguments) =>
        Invoke<T>(CurrentApiName(), arguments);

    internal static void NotReady() => Invoke(CurrentApiName());

    internal static void NotReady(params EditorApiArgument[] arguments) =>
        Invoke(CurrentApiName(), arguments);

    internal static IDisposable InstallBridge(IEditorBridge bridge)
    {
        var previous = InstalledBridge.Value;
        InstalledBridge.Value = bridge;
        return new EditorBridgeScope(previous);
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || (ACACIA_ENGINE_PACKAGE_ACACIA_UI && ACACIA_ENGINE_PACKAGE_ACACIA_RENDER)
    internal static IDisposable InstallNativeHost(IEditorHostTransport transport) =>
        InstallBridge(new EditorHostBridge(new NativeEditorHost(transport)));
#endif

    internal static T Invoke<T>(string api, params EditorApiArgument[] arguments)
    {
        var bridge = InstalledBridge.Value ?? throw new EditorBridgeUnavailableException();
        return bridge.Invoke<T>(api, ToArgumentDictionary(arguments));
    }

    internal static void Invoke(string api, params EditorApiArgument[] arguments)
    {
        var bridge = InstalledBridge.Value ?? throw new EditorBridgeUnavailableException();
        bridge.Invoke(api, ToArgumentDictionary(arguments));
    }

    internal static EditorApiArgument Arg(string name, object? value) => new(name, value);

    internal static string ApiName(Type declaringType, string memberName) =>
        $"{declaringType.FullName ?? throw new ArgumentException("Editor API type must have a full name.", nameof(declaringType))}.{memberName}";

    internal static bool IsApi(string api, Type declaringType, string memberName) =>
        api == ApiName(declaringType, memberName);

    private static IReadOnlyDictionary<string, object?> ToArgumentDictionary(EditorApiArgument[] arguments)
    {
        if (arguments.Length == 0)
        {
            return EmptyArguments.Value;
        }

        return arguments.ToDictionary(argument => argument.Name, argument => argument.Value);
    }

    private static string CurrentApiName()
    {
        var method = new StackFrame(2, false).GetMethod();
        var memberName = method?.Name ?? "Unknown";
        if (memberName.StartsWith("get_", StringComparison.Ordinal)
            || memberName.StartsWith("set_", StringComparison.Ordinal))
        {
            memberName = memberName[4..];
        }

        var declaringType = method?.DeclaringType?.FullName ?? "Acacia.Editor.Unknown";
        return $"{declaringType}.{memberName}";
    }

    private sealed class EditorBridgeScope : IDisposable
    {
        private readonly IEditorBridge? previous;
        private bool disposed;

        internal EditorBridgeScope(IEditorBridge? previous)
        {
            this.previous = previous;
        }

        public void Dispose()
        {
            if (disposed)
            {
                return;
            }

            InstalledBridge.Value = previous;
            disposed = true;
        }
    }

    private static class EmptyArguments
    {
        internal static readonly IReadOnlyDictionary<string, object?> Value =
            new Dictionary<string, object?>();
    }
}

internal readonly record struct EditorApiArgument(string Name, object? Value);

internal interface IEditorBridge
{
    T Invoke<T>(string api, IReadOnlyDictionary<string, object?> arguments);

    void Invoke(string api, IReadOnlyDictionary<string, object?> arguments);
}

internal sealed class EditorBridgeRouter : IEditorBridge
{
    private readonly Dictionary<string, Func<IReadOnlyDictionary<string, object?>, object?>> valueRoutes = new();
    private readonly Dictionary<string, Action<IReadOnlyDictionary<string, object?>>> voidRoutes = new();

    public EditorBridgeRouter Register<T>(
        string api,
        Func<IReadOnlyDictionary<string, object?>, T> route)
    {
        valueRoutes.Add(api, arguments => route(arguments));
        return this;
    }

    public EditorBridgeRouter Register(
        string api,
        Action<IReadOnlyDictionary<string, object?>> route)
    {
        voidRoutes.Add(api, route);
        return this;
    }

    public T Invoke<T>(string api, IReadOnlyDictionary<string, object?> arguments)
    {
        if (!valueRoutes.TryGetValue(api, out var route))
        {
            throw MissingRoute(api);
        }

        var value = route(arguments);
        if (value is T typed)
        {
            return typed;
        }

        if (value is null && default(T) is null)
        {
            return default!;
        }

        throw new InvalidOperationException(
            $"Editor bridge route '{api}' returned {value?.GetType().FullName ?? "null"} for requested type {typeof(T).FullName}.");
    }

    public void Invoke(string api, IReadOnlyDictionary<string, object?> arguments)
    {
        if (!voidRoutes.TryGetValue(api, out var route))
        {
            throw MissingRoute(api);
        }

        route(arguments);
    }

    private static EditorBridgeUnavailableException MissingRoute(string api) =>
        new($"The editor bridge has no route for '{api}'.");
}

/// <summary>Current editor play state.</summary>
public enum PlayModeState
{
    Edit,
    EnteringPlay,
    Playing,
    Paused,
    ExitingPlay,
}

/// <summary>High-level editor event category.</summary>
public enum EditorEventKind
{
    ProjectChanged,
    WorldChanged,
    SelectionChanged,
    AssetChanged,
    PlayModeChanged,
    WindowChanged,
    LayoutChanged,
    BuildChanged,
    ConsoleChanged,
    ProfilerChanged,
}

/// <summary>Small editor event envelope for plugin and window notifications.</summary>
public sealed record EditorEvent(
    EditorEventKind Kind,
    string Name,
    string Message,
    DateTimeOffset Timestamp);

/// <summary>Information about the currently opened editor project.</summary>
public sealed record EditorSession(
    string ProjectPath,
    string ProjectName,
    Version EngineVersion,
    bool IsDirty,
    PlayModeState PlayModeState);

/// <summary>Global editor application facade.</summary>
public static class EditorApplication
{
    public static event Action<PlayModeState>? PlayModeChanged;
    public static event Action<EditorSession>? ProjectChanged;
    public static event Action<string>? WorldChanged;
    public static event Action<EditorEvent>? EventReceived;
    public static event Action? Quitting;

    public static EditorSession Session => EditorApi.NotReady<EditorSession>();

    public static PlayModeState PlayModeState => EditorApi.NotReady<PlayModeState>();

    public static bool IsPlaying => PlayModeState is PlayModeState.Playing or PlayModeState.Paused;

    public static bool IsPaused => PlayModeState is PlayModeState.Paused;

    public static void EnterPlayMode() => EditorApi.NotReady();

    public static void PausePlayMode() => EditorApi.NotReady();

    public static void StepFrame() => EditorApi.NotReady();

    public static void ExitPlayMode() => EditorApi.NotReady();

    public static void SaveCurrentWorld() => EditorApi.NotReady();

    public static void SaveAll() => EditorApi.NotReady();

    public static void RepaintAll() => EditorApi.NotReady();

    internal static void RaisePlayModeChanged(PlayModeState state) => PlayModeChanged?.Invoke(state);

    internal static void RaiseProjectChanged(EditorSession session) => ProjectChanged?.Invoke(session);

    internal static void RaiseWorldChanged(string worldPath) => WorldChanged?.Invoke(worldPath);

    internal static void RaiseEvent(EditorEvent editorEvent) => EventReceived?.Invoke(editorEvent);

    internal static void RaiseQuitting() => Quitting?.Invoke();
}

/// <summary>Serializable transform snapshot used by hierarchy, inspector, viewport, and undo operations.</summary>
public readonly record struct EditorTransform3D(
    Vector3 Position,
    Quaternion Rotation,
    Vector3 Scale)
{
    public static EditorTransform3D Identity => new(Vector3.Zero, Quaternion.Identity, Vector3.One);
}

/// <summary>Serializable planar transform snapshot used by 2D hierarchy, inspector, viewport, and undo operations.</summary>
public readonly record struct EditorTransform2D(
    Vector2 Position,
    float Rotation,
    Vector2 Scale)
{
    public static EditorTransform2D Identity => new(Vector2.Zero, 0.0f, Vector2.One);
}

/// <summary>
/// Stable editor-side component identifier. The editor may discover schemas through CoreCLR reflection,
/// generated metadata, or explicit plugin registration, but persistent operations use this stable identifier.
/// </summary>
public readonly record struct ComponentTypeRef(string StableId, string DisplayName)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(StableId);

    public static ComponentTypeRef Empty => default;

    public override string ToString() => string.IsNullOrWhiteSpace(DisplayName) ? StableId ?? string.Empty : DisplayName;
}

/// <summary>Stable property path inside a component or settings object.</summary>
public readonly record struct PropertyPath(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public static PropertyPath Empty => default;

    public override string ToString() => Value ?? string.Empty;
}

/// <summary>Normalized editor rectangle.</summary>
public readonly record struct EditorRect(float X, float Y, float Width, float Height);

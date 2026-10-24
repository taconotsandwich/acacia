using System.Numerics;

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

    internal static IDisposable InstallBridge(IEditorBridge bridge)
    {
        var previous = InstalledBridge.Value;
        InstalledBridge.Value = bridge;
        return new EditorBridgeScope(previous);
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || (ACACIA_ENGINE_PACKAGE_ACACIA_UI && ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING)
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

    private static IReadOnlyDictionary<string, object?> ToArgumentDictionary(EditorApiArgument[] arguments)
    {
        if (arguments.Length == 0)
        {
            return EmptyArguments.Value;
        }

        return arguments.ToDictionary(argument => argument.Name, argument => argument.Value);
    }

    private sealed class EditorBridgeScope : IDisposable
    {
        private readonly IEditorBridge? previous;
        private bool disposed;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
        private readonly Acacia.Engine.Terrain2D.IShapeOutlineQuery? previousOutline;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
        private readonly Func<byte[]?, Acacia.Engine.Tilemap3D.ITileData3D>? previousTileData;
#endif

        internal EditorBridgeScope(IEditorBridge? previous)
        {
            this.previous = previous;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
            previousOutline = Acacia.Engine.Terrain2D.ShapeOutline.Query.Value;
            Acacia.Engine.Terrain2D.ShapeOutline.Query.Value = new EditorShapeOutlineQuery();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
            previousTileData = Acacia.Engine.Tilemap3D.TileData3D.Query.Value;
            Acacia.Engine.Tilemap3D.TileData3D.Query.Value = source => new EditorTileData3D(source);
#endif
        }

        public void Dispose()
        {
            if (disposed)
            {
                return;
            }

            InstalledBridge.Value = previous;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
            Acacia.Engine.Terrain2D.ShapeOutline.Query.Value = previousOutline;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
            Acacia.Engine.Tilemap3D.TileData3D.Query.Value = previousTileData;
#endif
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
    public static EditorSession Session => EditorApi.Invoke<EditorSession>(EditorRoutes.EDITOR_APPLICATION_SESSION);

    public static PlayModeState PlayModeState => EditorApi.Invoke<PlayModeState>(EditorRoutes.EDITOR_APPLICATION_PLAY_MODE_STATE);

    public static bool IsPlaying => PlayModeState is PlayModeState.Playing or PlayModeState.Paused;

    public static bool IsPaused => PlayModeState is PlayModeState.Paused;

    public static void EnterPlayMode() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_ENTER_PLAY_MODE);

    public static void PausePlayMode() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_PAUSE_PLAY_MODE);

    public static void StepFrame() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_STEP_FRAME);

    public static void ExitPlayMode() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_EXIT_PLAY_MODE);

    public static void SaveCurrentWorld() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_SAVE_CURRENT_WORLD);

    public static void SaveAll() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_SAVE_ALL);

    public static void RepaintAll() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_REPAINT_ALL);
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

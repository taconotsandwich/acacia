using System.Numerics;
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
    internal static T NotReady<T>() => throw new EditorBridgeUnavailableException();

    internal static void NotReady() => throw new EditorBridgeUnavailableException();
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
    SceneChanged,
    SelectionChanged,
    AssetChanged,
    PlayModeChanged,
    WindowChanged,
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
    public static event Action<EditorEvent>? EventReceived;

    public static EditorSession Session => EditorApi.NotReady<EditorSession>();

    public static PlayModeState PlayModeState => EditorApi.NotReady<PlayModeState>();

    public static bool IsPlaying => PlayModeState is PlayModeState.Playing or PlayModeState.Paused;

    public static void EnterPlayMode() => EditorApi.NotReady();

    public static void PausePlayMode() => EditorApi.NotReady();

    public static void StepFrame() => EditorApi.NotReady();

    public static void ExitPlayMode() => EditorApi.NotReady();

    public static void SaveCurrentScene() => EditorApi.NotReady();

    public static void SaveAll() => EditorApi.NotReady();

    internal static void RaisePlayModeChanged(PlayModeState state) => PlayModeChanged?.Invoke(state);

    internal static void RaiseEvent(EditorEvent editorEvent) => EventReceived?.Invoke(editorEvent);
}

/// <summary>Serializable transform snapshot used by hierarchy, inspector, viewport, and undo operations.</summary>
public readonly record struct EditorTransform(
    Vector3 Position,
    Quaternion Rotation,
    Vector3 Scale)
{
    public static EditorTransform Identity => new(Vector3.Zero, Quaternion.Identity, Vector3.One);
}

/// <summary>
/// Stable editor-side component identifier. The editor may discover schemas through CoreCLR reflection,
/// generated metadata, or explicit plugin registration, but persistent operations use this stable identifier.
/// </summary>
public readonly record struct ComponentTypeRef(string StableId, string DisplayName)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(StableId);

    public override string ToString() => string.IsNullOrWhiteSpace(DisplayName) ? StableId : DisplayName;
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

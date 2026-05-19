using System.Numerics;
using Acacia.Engine;

namespace Acacia.Editor.Viewports;

public readonly record struct ViewportId(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public override string ToString() => Value ?? string.Empty;
}

public enum ViewportMode
{
    Scene,
    Game,
}

public enum ViewportTool
{
    View,
    Move,
    Rotate,
    Scale,
    Rect,
}

public enum TransformSpace
{
    Global,
    Local,
}

public readonly record struct SnapSettings(
    bool Enabled,
    float MoveStep,
    float RotateDegrees,
    float ScaleStep);

public readonly record struct ViewportCameraState(
    Vector3 Position,
    Quaternion Rotation,
    float FieldOfView,
    float OrthographicSize,
    bool Orthographic,
    float Near,
    float Far);

public sealed record PickResult(
    bool Hit,
    EntityRef Entity,
    Vector3 WorldPosition,
    Vector3 WorldNormal);

public enum GizmoDragPhase
{
    Begin,
    Update,
    End,
    Cancel,
}

public sealed record GizmoDrag(
    GizmoDragPhase Phase,
    ViewportTool Tool,
    IReadOnlyList<EntityRef> Targets,
    Vector3 WorldDelta,
    Quaternion RotationDelta,
    Vector3 ScaleDelta);

/// <summary>Scene or game viewport facade.</summary>
public sealed class SceneViewport
{
    public SceneViewport(ViewportId id)
    {
        Id = id;
    }

    public ViewportId Id { get; }

    public ViewportMode Mode
    {
        get => EditorApi.NotReady<ViewportMode>();
        set => EditorApi.NotReady();
    }

    public ViewportCameraState Camera
    {
        get => EditorApi.NotReady<ViewportCameraState>();
        set => EditorApi.NotReady();
    }

    public ViewportTool ActiveTool
    {
        get => EditorApi.NotReady<ViewportTool>();
        set => EditorApi.NotReady();
    }

    public TransformSpace TransformSpace
    {
        get => EditorApi.NotReady<TransformSpace>();
        set => EditorApi.NotReady();
    }

    public SnapSettings SnapSettings
    {
        get => EditorApi.NotReady<SnapSettings>();
        set => EditorApi.NotReady();
    }

    public void FrameSelection() => EditorApi.NotReady();

    public void Focus(EntityRef entity) => EditorApi.NotReady();

    public PickResult Pick(Vector2 screenPosition) => EditorApi.NotReady<PickResult>();

    public void BeginGizmoDrag(GizmoDrag drag) => EditorApi.NotReady();

    public void UpdateGizmoDrag(GizmoDrag drag) => EditorApi.NotReady();

    public void EndGizmoDrag() => EditorApi.NotReady();

    public Texture2D Capture() => EditorApi.NotReady<Texture2D>();
}

/// <summary>Viewport registry facade used by editor chrome.</summary>
public static class SceneViewports
{
    public static SceneViewport Get(ViewportId id) => EditorApi.NotReady<SceneViewport>();

    public static IReadOnlyList<SceneViewport> GetOpenViewports() =>
        EditorApi.NotReady<IReadOnlyList<SceneViewport>>();

    public static SceneViewport Open(ViewportId id, ViewportMode mode) =>
        EditorApi.NotReady<SceneViewport>();

    public static void Close(ViewportId id) => EditorApi.NotReady();

    public static void SetViewportRect(ViewportId id, EditorRect rect) => EditorApi.NotReady();
}

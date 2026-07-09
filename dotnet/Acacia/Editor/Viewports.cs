using System.Numerics;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.UI;

namespace Acacia.Editor.Viewports;

public readonly record struct ViewportId(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public static ViewportId Empty => default;

    public override string ToString() => Value ?? string.Empty;
}

public enum ViewportMode
{
    World,
    Play,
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

public sealed record ViewportOptions(
    bool ShowGrid = true,
    bool ShowUiBounds = true,
    bool ShowCameraFrames = true,
    bool ShowIcons = true,
    bool ShowColliders = false,
    bool ShowNavigation = false,
    bool ShowLights = true,
    bool ShowAudio = false,
    bool ShowGizmos = true,
    bool ShowSelectionOutlines = true,
    bool SnapEnabled = false);

public sealed record PickResult(
    bool Hit,
    NodeRef Node,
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
    IReadOnlyList<NodeRef> Targets,
    Vector3 WorldDelta,
    Quaternion RotationDelta,
    Vector3 ScaleDelta);

public sealed record WorldGuiContext(
    Viewport Viewport,
    NodeRef? Target,
    Vector2 MousePosition,
    bool IsHotControl);

public sealed record EditorOverlayDescriptor(
    string Id,
    string Title,
    ViewportMode Mode,
    int Order);

/// <summary>Base class for editor viewport overlays.</summary>
public abstract class EditorOverlay
{
    public virtual void OnEnable(Viewport viewport)
    {
    }

    public virtual void OnDisable(Viewport viewport)
    {
    }

    public abstract VisualElement CreateOverlay(WorldGuiContext context);
}

/// <summary>Base class for editor gizmo and world-handle tools.</summary>
public abstract class EditorGizmo
{
    public virtual bool CanEdit(NodeRef node) => true;

    public virtual void OnWorldGUI(WorldGuiContext context)
    {
    }

    public virtual void OnDrawGizmos(Viewport viewport)
    {
    }
}

public static class EditorOverlayRegistry
{
    public static void Register<TOverlay>(EditorOverlayDescriptor descriptor, Func<TOverlay> factory)
        where TOverlay : EditorOverlay =>
        EditorApi.NotReady(
            EditorApi.Arg("overlayType", typeof(TOverlay)),
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("factory", factory));

    public static IReadOnlyList<EditorOverlayDescriptor> GetRegisteredOverlays() =>
        EditorApi.NotReady<IReadOnlyList<EditorOverlayDescriptor>>();

    public static VisualElement CreateOverlay(string id, WorldGuiContext context) =>
        EditorApi.NotReady<VisualElement>(
            EditorApi.Arg("id", id),
            EditorApi.Arg("context", context));
}

public static class EditorGizmos
{
    public static void Register<TGizmo>(ComponentTypeRef componentType, Func<TGizmo> factory)
        where TGizmo : EditorGizmo =>
        EditorApi.NotReady(
            EditorApi.Arg("gizmoType", typeof(TGizmo)),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("factory", factory));

    public static void InvokeWorldGUI(ComponentTypeRef componentType, WorldGuiContext context) =>
        EditorApi.NotReady(
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("context", context));

    public static void InvokeDrawGizmos(ComponentTypeRef componentType, Viewport viewport) =>
        EditorApi.NotReady(
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("viewport", viewport));

    public static void DrawLine(Vector3 from, Vector3 to, Color color) =>
        EditorApi.NotReady(
            EditorApi.Arg("from", from),
            EditorApi.Arg("to", to),
            EditorApi.Arg("color", color));

    public static void DrawWireCube(Vector3 center, Vector3 size, Color color) =>
        EditorApi.NotReady(
            EditorApi.Arg("center", center),
            EditorApi.Arg("size", size),
            EditorApi.Arg("color", color));

    public static void DrawWireSphere(Vector3 center, float radius, Color color) =>
        EditorApi.NotReady(
            EditorApi.Arg("center", center),
            EditorApi.Arg("radius", radius),
            EditorApi.Arg("color", color));
}

/// <summary>World or play viewport facade.</summary>
public sealed class Viewport
{
    public Viewport(ViewportId id)
    {
        Id = id;
    }

    public ViewportId Id { get; }

    public ViewportMode Mode
    {
        get => EditorApi.NotReady<ViewportMode>(EditorApi.Arg("id", Id));
        set => EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public ViewportCameraState Camera
    {
        get => EditorApi.NotReady<ViewportCameraState>(EditorApi.Arg("id", Id));
        set => EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public ViewportTool ActiveTool
    {
        get => EditorApi.NotReady<ViewportTool>(EditorApi.Arg("id", Id));
        set => EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public TransformSpace TransformSpace
    {
        get => EditorApi.NotReady<TransformSpace>(EditorApi.Arg("id", Id));
        set => EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public SnapSettings SnapSettings
    {
        get => EditorApi.NotReady<SnapSettings>(EditorApi.Arg("id", Id));
        set => EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public ViewportOptions Options
    {
        get => EditorApi.NotReady<ViewportOptions>(EditorApi.Arg("id", Id));
        set => EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public void FrameSelection() => EditorApi.NotReady(EditorApi.Arg("id", Id));

    public void Focus(NodeRef node) =>
        EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("node", node));

    public PickResult Pick(Vector2 screenPosition) =>
        EditorApi.NotReady<PickResult>(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("screenPosition", screenPosition));

    public void BeginGizmoDrag(GizmoDrag drag) =>
        EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("drag", drag));

    public void UpdateGizmoDrag(GizmoDrag drag) =>
        EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("drag", drag));

    public void EndGizmoDrag() => EditorApi.NotReady(EditorApi.Arg("id", Id));

    public void CancelGizmoDrag() => EditorApi.NotReady(EditorApi.Arg("id", Id));

    public Texture2D Capture() => EditorApi.NotReady<Texture2D>(EditorApi.Arg("id", Id));
}

/// <summary>Viewport registry facade used by editor chrome.</summary>
public static class Viewports
{
    public static Viewport Get(ViewportId id) =>
        EditorApi.NotReady<Viewport>(EditorApi.Arg("id", id));

    public static IReadOnlyList<Viewport> GetOpenViewports() =>
        EditorApi.NotReady<IReadOnlyList<Viewport>>();

    public static Viewport Open(ViewportId id, ViewportMode mode) =>
        EditorApi.NotReady<Viewport>(
            EditorApi.Arg("id", id),
            EditorApi.Arg("mode", mode));

    public static void Close(ViewportId id) =>
        EditorApi.NotReady(EditorApi.Arg("id", id));

    public static void SetViewportRect(ViewportId id, EditorRect rect) =>
        EditorApi.NotReady(
            EditorApi.Arg("id", id),
            EditorApi.Arg("rect", rect));
}

using System.Numerics;
using Acacia.Editor.World;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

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

/// <summary>
/// Declares an <see cref="EditorOverlay"/> subclass as a viewport overlay. The
/// generated declaration table lists it, so the editor knows the overlay
/// without running the assembly's code.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class OverlayAttribute : Attribute
{
    public OverlayAttribute(string id) => Id = id;

    /// <summary>The overlay's stable id.</summary>
    public string Id { get; }

    /// <summary>The title the viewport shows for the overlay; the class name when empty.</summary>
    public string Title { get; set; } = string.Empty;

    /// <summary>Whether the overlay is displayed until the user hides it.</summary>
    public bool DefaultDisplay { get; set; }
}

public sealed record EditorOverlayDescriptor(
    string Id,
    string Title,
    bool DefaultDisplay);

/// <summary>
/// Base class for editor viewport overlays. Each open viewport creates one
/// instance of every declared overlay and destroys it when the viewport closes
/// or the editor code unloads.
/// </summary>
public abstract class EditorOverlay
{
    /// <summary>The viewport this instance belongs to.</summary>
    public Viewport Viewport { get; private set; } = null!;

    /// <summary>Whether the overlay shows now. The viewport reads it each time it presents its overlays.</summary>
    protected virtual bool Visible => true;

    /// <summary>Runs once, when <paramref name="viewport"/> creates this instance.</summary>
    protected virtual void OnCreated(Viewport viewport)
    {
    }

    /// <summary>Runs once, before the viewport drops this instance.</summary>
    protected virtual void OnWillBeDestroyed()
    {
    }

    internal bool IsVisible => Visible;

    internal void Create(Viewport viewport)
    {
        Viewport = viewport;
        OnCreated(viewport);
    }

    internal void Destroy() => OnWillBeDestroyed();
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
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_EDITOR_OVERLAY_REGISTRY_REGISTER,
            EditorApi.Arg("overlayType", typeof(TOverlay)),
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("factory", factory));

    public static IReadOnlyList<EditorOverlayDescriptor> GetRegisteredOverlays() =>
        EditorApi.Invoke<IReadOnlyList<EditorOverlayDescriptor>>(EditorRoutes.VIEWPORTS_EDITOR_OVERLAY_REGISTRY_GET_REGISTERED_OVERLAYS);
}

public static class EditorGizmos
{
    public static void Register<TGizmo>(ComponentTypeRef componentType, Func<TGizmo> factory)
        where TGizmo : EditorGizmo =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_EDITOR_GIZMOS_REGISTER,
            EditorApi.Arg("gizmoType", typeof(TGizmo)),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("factory", factory));

    public static void InvokeWorldGUI(ComponentTypeRef componentType, WorldGuiContext context) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_EDITOR_GIZMOS_INVOKE_WORLD_GUI,
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("context", context));

    public static void InvokeDrawGizmos(ComponentTypeRef componentType, Viewport viewport) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_EDITOR_GIZMOS_INVOKE_DRAW_GIZMOS,
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("viewport", viewport));

    public static void DrawLine(Vector3 from, Vector3 to, Color color) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_EDITOR_GIZMOS_DRAW_LINE,
            EditorApi.Arg("from", from),
            EditorApi.Arg("to", to),
            EditorApi.Arg("color", color));

    public static void DrawWireCube(Vector3 center, Vector3 size, Color color) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_EDITOR_GIZMOS_DRAW_WIRE_CUBE,
            EditorApi.Arg("center", center),
            EditorApi.Arg("size", size),
            EditorApi.Arg("color", color));

    public static void DrawWireSphere(Vector3 center, float radius, Color color) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_EDITOR_GIZMOS_DRAW_WIRE_SPHERE,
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
        get => EditorApi.Invoke<ViewportMode>(EditorRoutes.VIEWPORTS_VIEWPORT_MODE, EditorApi.Arg("id", Id));
        set => EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_MODE,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public ViewportCameraState Camera
    {
        get => EditorApi.Invoke<ViewportCameraState>(EditorRoutes.VIEWPORTS_VIEWPORT_CAMERA, EditorApi.Arg("id", Id));
        set => EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_CAMERA,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public ViewportTool ActiveTool
    {
        get => EditorApi.Invoke<ViewportTool>(EditorRoutes.VIEWPORTS_VIEWPORT_ACTIVE_TOOL, EditorApi.Arg("id", Id));
        set => EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_ACTIVE_TOOL,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public TransformSpace TransformSpace
    {
        get => EditorApi.Invoke<TransformSpace>(EditorRoutes.VIEWPORTS_VIEWPORT_TRANSFORM_SPACE, EditorApi.Arg("id", Id));
        set => EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_TRANSFORM_SPACE,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public SnapSettings SnapSettings
    {
        get => EditorApi.Invoke<SnapSettings>(EditorRoutes.VIEWPORTS_VIEWPORT_SNAP_SETTINGS, EditorApi.Arg("id", Id));
        set => EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_SNAP_SETTINGS,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public ViewportOptions Options
    {
        get => EditorApi.Invoke<ViewportOptions>(EditorRoutes.VIEWPORTS_VIEWPORT_OPTIONS, EditorApi.Arg("id", Id));
        set => EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_OPTIONS,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("value", value));
    }

    public void FrameSelection() => EditorApi.Invoke(EditorRoutes.VIEWPORTS_VIEWPORT_FRAME_SELECTION, EditorApi.Arg("id", Id));

    public void Focus(NodeRef node) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_FOCUS,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("node", node));

    public PickResult Pick(Vector2 screenPosition) =>
        EditorApi.Invoke<PickResult>(
            EditorRoutes.VIEWPORTS_VIEWPORT_PICK,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("screenPosition", screenPosition));

    public void BeginGizmoDrag(GizmoDrag drag) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_BEGIN_GIZMO_DRAG,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("drag", drag));

    public void UpdateGizmoDrag(GizmoDrag drag) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_UPDATE_GIZMO_DRAG,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("drag", drag));

    public void EndGizmoDrag() => EditorApi.Invoke(EditorRoutes.VIEWPORTS_VIEWPORT_END_GIZMO_DRAG, EditorApi.Arg("id", Id));

    public void CancelGizmoDrag() => EditorApi.Invoke(EditorRoutes.VIEWPORTS_VIEWPORT_CANCEL_GIZMO_DRAG, EditorApi.Arg("id", Id));

    public Texture Capture() => EditorApi.Invoke<Texture>(EditorRoutes.VIEWPORTS_VIEWPORT_CAPTURE, EditorApi.Arg("id", Id));
}

/// <summary>Viewport registry facade used by editor chrome.</summary>
public static class Viewports
{
    public static Viewport Get(ViewportId id) =>
        EditorApi.Invoke<Viewport>(EditorRoutes.VIEWPORTS_VIEWPORTS_GET, EditorApi.Arg("id", id));

    public static IReadOnlyList<Viewport> GetOpenViewports() =>
        EditorApi.Invoke<IReadOnlyList<Viewport>>(EditorRoutes.VIEWPORTS_VIEWPORTS_GET_OPEN_VIEWPORTS);

    public static Viewport Open(ViewportId id, ViewportMode mode) =>
        EditorApi.Invoke<Viewport>(
            EditorRoutes.VIEWPORTS_VIEWPORTS_OPEN,
            EditorApi.Arg("id", id),
            EditorApi.Arg("mode", mode));

    public static void Close(ViewportId id) =>
        EditorApi.Invoke(EditorRoutes.VIEWPORTS_VIEWPORTS_CLOSE, EditorApi.Arg("id", id));

    public static void SetViewportRect(ViewportId id, EditorRect rect) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORTS_SET_VIEWPORT_RECT,
            EditorApi.Arg("id", id),
            EditorApi.Arg("rect", rect));
}

using System.Numerics;
using Acacia.Editor.World;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Viewports;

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
        set =>
            EditorApi.Invoke(
                EditorRoutes.VIEWPORTS_VIEWPORT_MODE,
                EditorApi.Arg("id", Id),
                EditorApi.Arg("value", value)
            );
    }

    public ViewportCameraState Camera
    {
        get => EditorApi.Invoke<ViewportCameraState>(EditorRoutes.VIEWPORTS_VIEWPORT_CAMERA, EditorApi.Arg("id", Id));
        set =>
            EditorApi.Invoke(
                EditorRoutes.VIEWPORTS_VIEWPORT_CAMERA,
                EditorApi.Arg("id", Id),
                EditorApi.Arg("value", value)
            );
    }

    public ViewportTool ActiveTool
    {
        get => EditorApi.Invoke<ViewportTool>(EditorRoutes.VIEWPORTS_VIEWPORT_ACTIVE_TOOL, EditorApi.Arg("id", Id));
        set =>
            EditorApi.Invoke(
                EditorRoutes.VIEWPORTS_VIEWPORT_ACTIVE_TOOL,
                EditorApi.Arg("id", Id),
                EditorApi.Arg("value", value)
            );
    }

    public TransformSpace TransformSpace
    {
        get =>
            EditorApi.Invoke<TransformSpace>(EditorRoutes.VIEWPORTS_VIEWPORT_TRANSFORM_SPACE, EditorApi.Arg("id", Id));
        set =>
            EditorApi.Invoke(
                EditorRoutes.VIEWPORTS_VIEWPORT_TRANSFORM_SPACE,
                EditorApi.Arg("id", Id),
                EditorApi.Arg("value", value)
            );
    }

    public SnapSettings SnapSettings
    {
        get => EditorApi.Invoke<SnapSettings>(EditorRoutes.VIEWPORTS_VIEWPORT_SNAP_SETTINGS, EditorApi.Arg("id", Id));
        set =>
            EditorApi.Invoke(
                EditorRoutes.VIEWPORTS_VIEWPORT_SNAP_SETTINGS,
                EditorApi.Arg("id", Id),
                EditorApi.Arg("value", value)
            );
    }

    public ViewportOptions Options
    {
        get => EditorApi.Invoke<ViewportOptions>(EditorRoutes.VIEWPORTS_VIEWPORT_OPTIONS, EditorApi.Arg("id", Id));
        set =>
            EditorApi.Invoke(
                EditorRoutes.VIEWPORTS_VIEWPORT_OPTIONS,
                EditorApi.Arg("id", Id),
                EditorApi.Arg("value", value)
            );
    }

    public void FrameSelection() =>
        EditorApi.Invoke(EditorRoutes.VIEWPORTS_VIEWPORT_FRAME_SELECTION, EditorApi.Arg("id", Id));

    public void Focus(NodeRef node) =>
        EditorApi.Invoke(EditorRoutes.VIEWPORTS_VIEWPORT_FOCUS, EditorApi.Arg("id", Id), EditorApi.Arg("node", node));

    public PickResult Pick(Vector2 screenPosition) =>
        EditorApi.Invoke<PickResult>(
            EditorRoutes.VIEWPORTS_VIEWPORT_PICK,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("screenPosition", screenPosition)
        );

    public void BeginGizmoDrag(GizmoDrag drag) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_BEGIN_GIZMO_DRAG,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("drag", drag)
        );

    public void UpdateGizmoDrag(GizmoDrag drag) =>
        EditorApi.Invoke(
            EditorRoutes.VIEWPORTS_VIEWPORT_UPDATE_GIZMO_DRAG,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("drag", drag)
        );

    public void EndGizmoDrag() =>
        EditorApi.Invoke(EditorRoutes.VIEWPORTS_VIEWPORT_END_GIZMO_DRAG, EditorApi.Arg("id", Id));

    public void CancelGizmoDrag() =>
        EditorApi.Invoke(EditorRoutes.VIEWPORTS_VIEWPORT_CANCEL_GIZMO_DRAG, EditorApi.Arg("id", Id));

    public RuntimeTexture Capture() =>
        EditorApi.Invoke<RuntimeTexture>(EditorRoutes.VIEWPORTS_VIEWPORT_CAPTURE, EditorApi.Arg("id", Id));
}

namespace Acacia.Editor.Viewports;

/// <summary>World or play viewport facade.</summary>
public sealed class Viewport
{
    public Viewport(ViewportId id)
    {
        Id = id;
    }

    public ViewportId Id { get; }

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
}

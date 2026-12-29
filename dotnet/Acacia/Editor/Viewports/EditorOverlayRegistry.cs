namespace Acacia.Editor.Viewports;

public static class EditorOverlayRegistry
{
    public static IDisposable Register<TOverlay>(EditorOverlayDescriptor descriptor, Func<TOverlay> factory)
        where TOverlay : EditorOverlay => EditorApi.NativeHost.Overlays.Register(descriptor, factory);

    public static IReadOnlyList<EditorOverlayDescriptor> GetRegisteredOverlays() =>
        EditorApi.Invoke<IReadOnlyList<EditorOverlayDescriptor>>(
            RouteIds.EDITOR_WINDOW_OVERLAY_REGISTRY_GET_REGISTERED_OVERLAYS
        );
}

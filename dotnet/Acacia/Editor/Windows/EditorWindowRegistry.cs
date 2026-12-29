namespace Acacia.Editor.Windows;

public static class EditorWindowRegistry
{
    public static IDisposable Register<TWindow>(EditorWindowDescriptor descriptor, Func<TWindow> factory)
        where TWindow : EditorWindow => Register(typeof(TWindow), descriptor, factory);

    internal static IDisposable Register(
        Type windowType,
        EditorWindowDescriptor descriptor,
        Func<EditorWindow> factory
    ) => EditorApi.NativeHost.Windows.Register(windowType, descriptor, factory);

    public static IReadOnlyList<EditorWindowDescriptor> GetRegisteredWindows() =>
        EditorApi.Invoke<IReadOnlyList<EditorWindowDescriptor>>(
            RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS
        );

    public static void Close(string id) =>
        EditorApi.Invoke(RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_CLOSE, EditorApi.Arg("id", id));

    public static IReadOnlyList<string> GetOpenWindows() =>
        EditorApi.Invoke<IReadOnlyList<string>>(RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_GET_OPEN_WINDOWS);
}

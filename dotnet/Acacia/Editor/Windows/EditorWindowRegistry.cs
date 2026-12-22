namespace Acacia.Editor.Windows;

public static class EditorWindowRegistry
{
    public static void Register<TWindow>(EditorWindowDescriptor descriptor, Func<TWindow> factory)
        where TWindow : EditorWindow => Register(typeof(TWindow), descriptor, factory);

    internal static void Register(Type windowType, EditorWindowDescriptor descriptor, Func<EditorWindow> factory) =>
        EditorApi.Invoke(
            Routes.EDITOR_WINDOW_WINDOW_REGISTRY_REGISTER,
            EditorApi.Arg("windowType", windowType),
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("factory", factory)
        );

    public static IReadOnlyList<EditorWindowDescriptor> GetRegisteredWindows() =>
        EditorApi.Invoke<IReadOnlyList<EditorWindowDescriptor>>(
            Routes.EDITOR_WINDOW_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS
        );

    public static void Close(string id) =>
        EditorApi.Invoke(Routes.EDITOR_WINDOW_WINDOW_REGISTRY_CLOSE, EditorApi.Arg("id", id));

    public static IReadOnlyList<string> GetOpenWindows() =>
        EditorApi.Invoke<IReadOnlyList<string>>(Routes.EDITOR_WINDOW_WINDOW_REGISTRY_GET_OPEN_WINDOWS);
}

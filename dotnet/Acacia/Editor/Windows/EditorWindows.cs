namespace Acacia.Editor.Windows;

public static class EditorWindows
{
    public static TWindow Open<TWindow>()
        where TWindow : EditorWindow =>
        EditorApi.Invoke<TWindow>(
            EditorRoutes.WINDOWS_EDITOR_WINDOWS_OPEN,
            EditorApi.Arg("windowType", typeof(TWindow))
        );

    public static TWindow OpenNew<TWindow>()
        where TWindow : EditorWindow =>
        EditorApi.Invoke<TWindow>(
            EditorRoutes.WINDOWS_EDITOR_WINDOWS_OPEN_NEW,
            EditorApi.Arg("windowType", typeof(TWindow))
        );

    public static bool TryFind<TWindow>([System.Diagnostics.CodeAnalysis.NotNullWhen(true)] out TWindow? window)
        where TWindow : EditorWindow
    {
        window = EditorApi.Invoke<TWindow?>(
            EditorRoutes.WINDOWS_EDITOR_WINDOWS_TRY_FIND,
            EditorApi.Arg("windowType", typeof(TWindow))
        );
        return window is not null;
    }
}

namespace Acacia.Editor.Windows;

public static class Docking
{
    public static IReadOnlyList<DockLayout> GetLayouts() =>
        EditorApi.Invoke<IReadOnlyList<DockLayout>>(EditorRoutes.WINDOWS_DOCKING_GET_LAYOUTS);

    public static void SaveLayout(DockLayout layout) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_DOCKING_SAVE_LAYOUT, EditorApi.Arg("layout", layout));

    public static void LoadLayout(string id) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_DOCKING_LOAD_LAYOUT, EditorApi.Arg("id", id));

    public static void ResetLayout() => EditorApi.Invoke(EditorRoutes.WINDOWS_DOCKING_RESET_LAYOUT);

    public static void MoveWindow(string windowId, DockTarget target) =>
        EditorApi.Invoke(
            EditorRoutes.WINDOWS_DOCKING_MOVE_WINDOW,
            EditorApi.Arg("windowId", windowId),
            EditorApi.Arg("target", target)
        );
}

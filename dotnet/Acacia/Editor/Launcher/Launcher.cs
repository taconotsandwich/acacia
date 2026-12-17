namespace Acacia.Editor.Launcher;

/// <summary>Editor launcher facade for recent projects and project creation.</summary>
internal static class Launcher
{
    public static IReadOnlyList<LauncherProjectInfo> RecentProjects =>
        EditorApi.Invoke<IReadOnlyList<LauncherProjectInfo>>(EditorRoutes.LAUNCHER_LAUNCHER_RECENT_PROJECTS);

    public static LauncherSettings Settings
    {
        get => EditorApi.Invoke<LauncherSettings>(EditorRoutes.LAUNCHER_LAUNCHER_SETTINGS);
        set => EditorApi.Invoke(EditorRoutes.LAUNCHER_LAUNCHER_SETTINGS, EditorApi.Arg("value", value));
    }

    public static LauncherProjectStatus ValidateProjectPath(string path) =>
        EditorApi.Invoke<LauncherProjectStatus>(
            EditorRoutes.LAUNCHER_LAUNCHER_VALIDATE_PROJECT_PATH,
            EditorApi.Arg("path", path)
        );

    public static LauncherProjectInfo CreateProject(NewProjectOptions options) =>
        EditorApi.Invoke<LauncherProjectInfo>(
            EditorRoutes.LAUNCHER_LAUNCHER_CREATE_PROJECT,
            EditorApi.Arg("options", options)
        );

    public static LauncherProjectInfo RegisterExistingProject(string path) =>
        EditorApi.Invoke<LauncherProjectInfo>(
            EditorRoutes.LAUNCHER_LAUNCHER_REGISTER_EXISTING_PROJECT,
            EditorApi.Arg("path", path)
        );

    public static void RemoveRecentProject(string path) =>
        EditorApi.Invoke(EditorRoutes.LAUNCHER_LAUNCHER_REMOVE_RECENT_PROJECT, EditorApi.Arg("path", path));

    public static void OpenProject(string path) =>
        EditorApi.Invoke(EditorRoutes.LAUNCHER_LAUNCHER_OPEN_PROJECT, EditorApi.Arg("path", path));
}

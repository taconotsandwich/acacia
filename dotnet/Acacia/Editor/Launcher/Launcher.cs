using Acacia.Editor.Assets;

namespace Acacia.Editor.Launcher;

/// <summary>The launcher's project list and settings.</summary>
internal static class Launcher
{
    public static IReadOnlyList<LauncherProjectInfo> RecentProjects =>
        EditorApi.Invoke<IReadOnlyList<LauncherProjectInfo>>(RouteIds.LAUNCHER_PROJECTS_LIST);

    public static LauncherSettings Settings
    {
        get => EditorApi.Invoke<LauncherSettings>(RouteIds.LAUNCHER_SETTINGS_GET);
        set =>
            EditorApi.Invoke(
                RouteIds.LAUNCHER_SETTINGS_SET,
                EditorApi.Arg("projectRoot", value.ProjectRoot),
                EditorApi.Arg("graphicsBackend", value.GraphicsBackend)
            );
    }

    public static LauncherProjectStatus ValidateProjectPath(string path) =>
        EditorApi.Invoke<LauncherProjectStatus>(RouteIds.LAUNCHER_PROJECTS_CHECK, EditorApi.Arg("path", path));

    public static LauncherProjectInfo CreateProject(NewProjectOptions options) =>
        EditorApi.Invoke<LauncherProjectInfo>(RouteIds.LAUNCHER_PROJECTS_CREATE, EditorApi.Arg("options", options));

    public static LauncherProjectInfo RegisterExistingProject(string path) =>
        EditorApi.Invoke<LauncherProjectInfo>(RouteIds.LAUNCHER_PROJECTS_REGISTER, EditorApi.Arg("path", path));

    public static void RemoveRecentProject(string path) =>
        EditorApi.Invoke(RouteIds.LAUNCHER_PROJECTS_REMOVE, EditorApi.Arg("path", path));

    /// <summary>
    /// Start an editor on a project no editor has open. Its job ends when the
    /// editor is ready.
    /// </summary>
    public static EditorJobStart StartEditor(string project, bool headless = false) =>
        EditorApi.Invoke<EditorJobStart>(
            RouteIds.LAUNCHER_EDITOR_START,
            EditorApi.Arg("project", project),
            EditorApi.Arg("headless", headless)
        );
}

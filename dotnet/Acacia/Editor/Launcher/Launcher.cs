namespace Acacia.Editor.Launcher;

/// <summary>Launcher theme selection.</summary>
public enum LauncherTheme
{
    System,
    Dark,
    Light,
}

/// <summary>Status returned when checking whether a directory is an Acacia project.</summary>
public enum LauncherProjectStatusKind
{
    Valid,
    DirectoryMissing,
    ManifestMissing,
    ManifestInvalid,
    EngineVersionMismatch,
}

public sealed record LauncherSettings(
    string DefaultProjectDirectory,
    LauncherTheme Theme);

public sealed record LauncherProjectStatus(
    LauncherProjectStatusKind Kind,
    string Name,
    string EngineVersion,
    string Message);

public sealed record LauncherProjectInfo(
    string Path,
    string Name,
    string EngineVersion,
    DateTimeOffset LastOpened,
    LauncherProjectStatusKind Status);

public sealed record NewProjectOptions(
    string Name,
    string Location,
    string TemplateId);

/// <summary>Editor launcher facade for recent projects and project creation.</summary>
public static class Launcher
{
    public static IReadOnlyList<LauncherProjectInfo> RecentProjects =>
        EditorApi.Invoke<IReadOnlyList<LauncherProjectInfo>>(EditorRoutes.LAUNCHER_LAUNCHER_RECENT_PROJECTS);

    public static LauncherSettings Settings
    {
        get => EditorApi.Invoke<LauncherSettings>(EditorRoutes.LAUNCHER_LAUNCHER_SETTINGS);
        set => EditorApi.Invoke(EditorRoutes.LAUNCHER_LAUNCHER_SETTINGS, EditorApi.Arg("value", value));
    }

    public static LauncherProjectStatus ValidateProjectPath(string path) =>
        EditorApi.Invoke<LauncherProjectStatus>(EditorRoutes.LAUNCHER_LAUNCHER_VALIDATE_PROJECT_PATH, EditorApi.Arg("path", path));

    public static LauncherProjectInfo CreateProject(NewProjectOptions options) =>
        EditorApi.Invoke<LauncherProjectInfo>(EditorRoutes.LAUNCHER_LAUNCHER_CREATE_PROJECT, EditorApi.Arg("options", options));

    public static LauncherProjectInfo RegisterExistingProject(string path) =>
        EditorApi.Invoke<LauncherProjectInfo>(EditorRoutes.LAUNCHER_LAUNCHER_REGISTER_EXISTING_PROJECT, EditorApi.Arg("path", path));

    public static void RemoveRecentProject(string path) =>
        EditorApi.Invoke(EditorRoutes.LAUNCHER_LAUNCHER_REMOVE_RECENT_PROJECT, EditorApi.Arg("path", path));

    public static void OpenProject(string path) =>
        EditorApi.Invoke(EditorRoutes.LAUNCHER_LAUNCHER_OPEN_PROJECT, EditorApi.Arg("path", path));
}

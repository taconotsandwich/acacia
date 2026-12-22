namespace Acacia.Editor.Launcher;

internal sealed record LauncherProjectInfo(
    string Path,
    string Name,
    string EngineVersion,
    DateTimeOffset? LastOpened,
    LauncherProjectStatusKind Status
);

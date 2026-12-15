namespace Acacia.Editor.Launcher;

public sealed record LauncherProjectInfo(
    string Path,
    string Name,
    string EngineVersion,
    DateTimeOffset LastOpened,
    LauncherProjectStatusKind Status
);

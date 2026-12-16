namespace Acacia.Editor.Launcher;

public sealed record LauncherProjectStatus(
    LauncherProjectStatusKind Kind,
    string Name,
    string EngineVersion,
    string Message
);

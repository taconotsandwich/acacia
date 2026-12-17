namespace Acacia.Editor.Launcher;

internal sealed record LauncherProjectStatus(
    LauncherProjectStatusKind Kind,
    string Name,
    string EngineVersion,
    string Message
);

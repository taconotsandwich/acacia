namespace Acacia.Editor.Launcher;

/// <summary>Status returned when checking whether a directory is an Acacia project.</summary>
internal enum LauncherProjectStatusKind
{
    Valid,
    DirectoryMissing,
    ManifestMissing,
    ManifestInvalid,
    EngineVersionMismatch,
}

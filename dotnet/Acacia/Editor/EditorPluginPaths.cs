namespace Acacia.Editor;

/// <summary>
/// The editor assemblies a startup session loads after Acacia.Editor: the
/// configured plugin packages, then the open project's script assembly; and
/// the engine packages the project enables, whose editor surfaces it shows.
/// <see cref="CancelGraceMilliseconds"/> is how long the work the session's
/// code started gets to end once the code begins to unload; the host sets
/// it, as it sets the grace of a cancelled invocation.
/// <see cref="ProjectIdentity"/> and <see cref="SavedWindows"/> carry the
/// project identity and decoded window states supplied in memory by the host
/// window-state store.
/// </summary>
internal sealed record EditorPluginPaths(
    IReadOnlyList<string> Packages,
    string? Project,
    IReadOnlyList<string> EnginePackages,
    int CancelGraceMilliseconds,
    string? ProjectIdentity = null,
    IReadOnlyList<EditorPluginBootstrap.EditorWindowState>? SavedWindows = null
)
{
    public static EditorPluginPaths None { get; } = new(Array.Empty<string>(), null, Array.Empty<string>(), 0);

    public IReadOnlyList<string> All => Project is null ? Packages : [.. Packages, Project];
}

namespace Acacia.Editor.Build;

/// <summary>
/// Structured outcome of a player build. <paramref name="Stages"/> is empty
/// and <paramref name="BundleSize"/> is <see langword="null"/> when the build
/// produced none.
/// </summary>
public sealed record BuildReport(
    BuildProfileId Profile,
    BuildResultKind Result,
    string OutputPath,
    string? ExecutablePath,
    TimeSpan Duration,
    IReadOnlyList<string> Warnings,
    IReadOnlyList<string> Errors,
    IReadOnlyList<BuildStageTiming> Stages,
    BundleSizeSummary? BundleSize
);

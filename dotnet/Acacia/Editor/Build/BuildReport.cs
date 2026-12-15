namespace Acacia.Editor.Build;

public sealed record BuildReport(
    BuildProfileId Profile,
    BuildResultKind Result,
    string OutputPath,
    TimeSpan Duration,
    IReadOnlyList<string> Warnings,
    IReadOnlyList<string> Errors
);

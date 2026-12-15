namespace Acacia.Engine.Tests;

internal sealed class NativeFfiProbeResult
{
    private NativeFfiProbeResult(
        bool isAvailable,
        NativeFfiProbeFailure? failure,
        string subject,
        string? selectedPath,
        IEnumerable<string> attemptedPaths,
        string? exportName,
        string detail)
    {
        IsAvailable = isAvailable;
        Failure = failure;
        Subject = subject;
        SelectedPath = selectedPath;
        AttemptedPaths = attemptedPaths.ToArray();
        ExportName = exportName;
        Detail = detail;
    }

    internal bool IsAvailable { get; }

    internal NativeFfiProbeFailure? Failure { get; }

    internal string Subject { get; }

    internal string? SelectedPath { get; }

    internal IReadOnlyList<string> AttemptedPaths { get; }

    internal string? ExportName { get; }

    internal string Detail { get; }

    internal static NativeFfiProbeResult Available(
        string subject,
        string? selectedPath,
        IEnumerable<string> attemptedPaths,
        string? exportName = null) =>
        new(
            true,
            null,
            subject,
            selectedPath,
            attemptedPaths,
            exportName,
            "probe succeeded");

    internal static NativeFfiProbeResult Unavailable(
        NativeFfiProbeFailure failure,
        string subject,
        string? selectedPath,
        IEnumerable<string> attemptedPaths,
        string? exportName,
        string detail) =>
        new(
            false,
            failure,
            subject,
            selectedPath,
            attemptedPaths,
            exportName,
            detail);

    internal NativeFfiProbeResult ForCapability(string capability) =>
        IsAvailable
            ? Available(capability, SelectedPath, AttemptedPaths, ExportName)
            : Unavailable(
                Failure!.Value,
                capability,
                SelectedPath,
                AttemptedPaths,
                ExportName,
                Detail);

    internal string Describe()
    {
        string selected = SelectedPath is null ? "<none>" : Quote(SelectedPath);
        string attempted = AttemptedPaths.Count == 0
            ? "[]"
            : $"[{string.Join(", ", AttemptedPaths.Select(Quote))}]";
        string export = ExportName is null ? "<none>" : Quote(ExportName);
        string failure = Failure?.ToString() ?? "None";
        return $"subject={Quote(Subject)} failure={failure} selected={selected} " +
            $"attempted_paths={attempted} export={export} detail={Quote(Detail)}";
    }

    private static string Quote(string value) =>
        $"'{value.Replace("\\", "\\\\", StringComparison.Ordinal)
            .Replace("'", "\\'", StringComparison.Ordinal)
            .Replace("\r", "\\r", StringComparison.Ordinal)
            .Replace("\n", "\\n", StringComparison.Ordinal)
            .Replace("\t", "\\t", StringComparison.Ordinal)
            .Replace("\0", "\\0", StringComparison.Ordinal)}'";
}

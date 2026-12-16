namespace Acacia.Engine.Tests;

internal sealed class NativeFfiRuntimeState
{
    internal NativeFfiRuntimeState(IntPtr handle, string? selectedPath, NativeFfiProbeResult bootstrap)
    {
        Handle = handle;
        SelectedPath = selectedPath;
        Bootstrap = bootstrap;
    }

    internal IntPtr Handle { get; }

    internal string? SelectedPath { get; }

    internal NativeFfiProbeResult Bootstrap { get; }

    internal NativeFfiProbeResult ProbeExports(
        string capability,
        IReadOnlyList<string> exportNames,
        INativeLibraryProbe nativeLibrary
    )
    {
        ValidateExportContract(capability, exportNames);
        if (!Bootstrap.IsAvailable)
            return Bootstrap.ForCapability(capability);

        var missingExports = new List<string>();
        foreach (string exportName in exportNames)
        {
            try
            {
                if (!nativeLibrary.TryGetExport(Handle, exportName, out _))
                    missingExports.Add(exportName);
            }
            catch (Exception error)
            {
                return NativeFfiProbeResult.Unavailable(
                    NativeFfiProbeFailure.ProbeFailed,
                    capability,
                    SelectedPath,
                    Bootstrap.AttemptedPaths,
                    exportName,
                    FormatException("export probe threw", error)
                );
            }
        }

        if (missingExports.Count > 0)
        {
            return NativeFfiProbeResult.Unavailable(
                NativeFfiProbeFailure.ExportMissing,
                capability,
                SelectedPath,
                Bootstrap.AttemptedPaths,
                missingExports[0],
                $"loaded runtime is missing exports " + $"[{string.Join(", ", missingExports.Select(Quote))}]"
            );
        }

        return NativeFfiProbeResult.Available(
            capability,
            SelectedPath,
            Bootstrap.AttemptedPaths,
            exportNames.Count == 1 ? exportNames[0] : null
        );
    }

    private static string FormatException(string prefix, Exception error) =>
        $"{prefix}: {error.GetType().FullName}: {error.Message}";

    private static string Quote(string value) => $"'{value.Replace("'", "\\'", StringComparison.Ordinal)}'";

    private static void ValidateExportContract(string capability, IReadOnlyList<string> exportNames)
    {
        if (exportNames.Count == 0)
        {
            throw new NativeFfiRequirementException(
                NativeFfiRequirement.InvalidProbeCode,
                $"native FFI capability '{capability}' declares no required exports"
            );
        }

        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (string exportName in exportNames)
        {
            if (string.IsNullOrWhiteSpace(exportName))
            {
                throw new NativeFfiRequirementException(
                    NativeFfiRequirement.InvalidProbeCode,
                    $"native FFI capability '{capability}' declares a blank export"
                );
            }
            if (!seen.Add(exportName))
            {
                throw new NativeFfiRequirementException(
                    NativeFfiRequirement.InvalidProbeCode,
                    $"native FFI capability '{capability}' declares duplicate export " + $"'{exportName}'"
                );
            }
        }
    }
}

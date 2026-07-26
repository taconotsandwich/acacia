using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

internal interface INativeLibraryProbe
{
    IntPtr Load(string path);

    IntPtr GetMainProgramHandle();

    bool TryGetExport(IntPtr handle, string exportName, out IntPtr address);
}

internal sealed class SystemNativeLibraryProbe : INativeLibraryProbe
{
    internal static readonly SystemNativeLibraryProbe Instance = new();

    private SystemNativeLibraryProbe()
    {
    }

    public IntPtr Load(string path) => NativeLibrary.Load(path);

    public IntPtr GetMainProgramHandle() => NativeLibrary.GetMainProgramHandle();

    public bool TryGetExport(IntPtr handle, string exportName, out IntPtr address) =>
        NativeLibrary.TryGetExport(handle, exportName, out address);
}

internal sealed class NativeFfiLibraryLocation
{
    internal NativeFfiLibraryLocation(
        string? selectedPath,
        IEnumerable<string> attemptedPaths)
    {
        SelectedPath = selectedPath;
        AttemptedPaths = attemptedPaths.ToArray();
    }

    internal string? SelectedPath { get; }

    internal IReadOnlyList<string> AttemptedPaths { get; }
}

internal static class NativeFfiLibraryLocator
{
    internal static NativeFfiLibraryLocation Locate(
        string assemblyDirectory,
        string libraryFileName,
        Func<string, bool> fileExists)
    {
        string start = Path.GetFullPath(assemblyDirectory);
        string? workspaceRoot = FindWorkspaceRoot(start, fileExists);
        var attempted = new List<string>();

        if (workspaceRoot is not null)
        {
            string candidate = Path.Combine(
                workspaceRoot,
                "target",
                "debug",
                libraryFileName);
            attempted.Add(candidate);
            return new NativeFfiLibraryLocation(
                fileExists(candidate) ? candidate : null,
                attempted);
        }

        string staged = Path.Combine(start, libraryFileName);
        attempted.Add(staged);
        return new NativeFfiLibraryLocation(
            fileExists(staged) ? staged : null,
            attempted);
    }

    private static string? FindWorkspaceRoot(
        string start,
        Func<string, bool> fileExists)
    {
        DirectoryInfo? cursor = new(start);
        while (cursor is not null)
        {
            if (fileExists(Path.Combine(cursor.FullName, "Cargo.toml")))
                return cursor.FullName;
            cursor = cursor.Parent;
        }
        return null;
    }
}

internal sealed class NativeFfiRuntimeState
{
    internal NativeFfiRuntimeState(
        IntPtr handle,
        string? selectedPath,
        NativeFfiProbeResult bootstrap)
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
        INativeLibraryProbe nativeLibrary)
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
                    FormatException("export probe threw", error));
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
                $"loaded runtime is missing exports " +
                $"[{string.Join(", ", missingExports.Select(Quote))}]");
        }

        return NativeFfiProbeResult.Available(
            capability,
            SelectedPath,
            Bootstrap.AttemptedPaths,
            exportNames.Count == 1 ? exportNames[0] : null);
    }

    private static string FormatException(string prefix, Exception error) =>
        $"{prefix}: {error.GetType().FullName}: {error.Message}";

    private static string Quote(string value) =>
        $"'{value.Replace("'", "\\'", StringComparison.Ordinal)}'";

    private static void ValidateExportContract(
        string capability,
        IReadOnlyList<string> exportNames)
    {
        if (exportNames.Count == 0)
        {
            throw new NativeFfiRequirementException(
                NativeFfiRequirement.InvalidProbeCode,
                $"native FFI capability '{capability}' declares no required exports");
        }

        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (string exportName in exportNames)
        {
            if (string.IsNullOrWhiteSpace(exportName))
            {
                throw new NativeFfiRequirementException(
                    NativeFfiRequirement.InvalidProbeCode,
                    $"native FFI capability '{capability}' declares a blank export");
            }
            if (!seen.Add(exportName))
            {
                throw new NativeFfiRequirementException(
                    NativeFfiRequirement.InvalidProbeCode,
                    $"native FFI capability '{capability}' declares duplicate export " +
                    $"'{exportName}'");
            }
        }
    }
}

internal static class NativeFfiRuntimeProbe
{
    internal const string BootstrapExport = "acacia_node_find_by_id";

    internal static NativeFfiRuntimeState Probe(
        string assemblyDirectory,
        string libraryFileName,
        Func<string, bool> fileExists,
        INativeLibraryProbe nativeLibrary)
    {
        NativeFfiLibraryLocation location;
        try
        {
            location = NativeFfiLibraryLocator.Locate(
                assemblyDirectory,
                libraryFileName,
                fileExists);
        }
        catch (Exception error)
        {
            return Failure(
                NativeFfiProbeFailure.ProbeFailed,
                null,
                [],
                null,
                FormatException("runtime library discovery threw", error));
        }

        if (location.SelectedPath is not null)
            return ProbeLibrary(location, nativeLibrary);
        return ProbeMainProgram(location, nativeLibrary);
    }

    private static NativeFfiRuntimeState ProbeLibrary(
        NativeFfiLibraryLocation location,
        INativeLibraryProbe nativeLibrary)
    {
        IntPtr handle;
        try
        {
            handle = nativeLibrary.Load(location.SelectedPath!);
        }
        catch (Exception error)
        {
            return Failure(
                NativeFfiProbeFailure.LibraryLoadFailed,
                location.SelectedPath,
                location.AttemptedPaths,
                null,
                FormatException(
                    $"loading '{location.SelectedPath}' threw",
                    error));
        }

        if (handle == IntPtr.Zero)
        {
            return Failure(
                NativeFfiProbeFailure.LibraryLoadFailed,
                location.SelectedPath,
                location.AttemptedPaths,
                null,
                $"loading '{location.SelectedPath}' returned a zero handle");
        }

        return ProbeBootstrapExport(
            handle,
            location.SelectedPath!,
            location.AttemptedPaths,
            nativeLibrary);
    }

    private static NativeFfiRuntimeState ProbeMainProgram(
        NativeFfiLibraryLocation location,
        INativeLibraryProbe nativeLibrary)
    {
        IntPtr handle;
        try
        {
            handle = nativeLibrary.GetMainProgramHandle();
        }
        catch (Exception error)
        {
            return Failure(
                NativeFfiProbeFailure.ProbeFailed,
                null,
                location.AttemptedPaths,
                BootstrapExport,
                FormatException("main-program handle probe threw", error));
        }

        if (handle == IntPtr.Zero)
        {
            return Failure(
                NativeFfiProbeFailure.LibraryNotFound,
                null,
                location.AttemptedPaths,
                BootstrapExport,
                "no runtime library candidate exists and the main-program handle is zero");
        }

        try
        {
            if (!nativeLibrary.TryGetExport(handle, BootstrapExport, out _))
            {
                return Failure(
                    NativeFfiProbeFailure.LibraryNotFound,
                    null,
                    location.AttemptedPaths,
                    BootstrapExport,
                    $"no runtime library candidate exists and the main program " +
                    $"does not export '{BootstrapExport}'");
            }
        }
        catch (Exception error)
        {
            return Failure(
                NativeFfiProbeFailure.ProbeFailed,
                null,
                location.AttemptedPaths,
                BootstrapExport,
                FormatException("main-program export probe threw", error));
        }

        return Success(handle, "@main", location.AttemptedPaths);
    }

    private static NativeFfiRuntimeState ProbeBootstrapExport(
        IntPtr handle,
        string selectedPath,
        IReadOnlyList<string> attemptedPaths,
        INativeLibraryProbe nativeLibrary)
    {
        try
        {
            if (!nativeLibrary.TryGetExport(handle, BootstrapExport, out _))
            {
                return Failure(
                    NativeFfiProbeFailure.ExportMissing,
                    selectedPath,
                    attemptedPaths,
                    BootstrapExport,
                    $"loaded runtime does not export bootstrap symbol '{BootstrapExport}'");
            }
        }
        catch (Exception error)
        {
            return Failure(
                NativeFfiProbeFailure.ProbeFailed,
                selectedPath,
                attemptedPaths,
                BootstrapExport,
                FormatException("bootstrap export probe threw", error));
        }

        return Success(handle, selectedPath, attemptedPaths);
    }

    private static NativeFfiRuntimeState Success(
        IntPtr handle,
        string selectedPath,
        IEnumerable<string> attemptedPaths) =>
        new(
            handle,
            selectedPath,
            NativeFfiProbeResult.Available(
                "runtime-bootstrap",
                selectedPath,
                attemptedPaths,
                BootstrapExport));

    private static NativeFfiRuntimeState Failure(
        NativeFfiProbeFailure failure,
        string? selectedPath,
        IEnumerable<string> attemptedPaths,
        string? exportName,
        string detail) =>
        new(
            IntPtr.Zero,
            selectedPath,
            NativeFfiProbeResult.Unavailable(
                failure,
                "runtime-bootstrap",
                selectedPath,
                attemptedPaths,
                exportName,
                detail));

    private static string FormatException(string prefix, Exception error) =>
        $"{prefix}: {error.GetType().FullName}: {error.Message}";
}

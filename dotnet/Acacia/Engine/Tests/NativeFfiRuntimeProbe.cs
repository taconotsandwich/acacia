namespace Acacia.Engine.Tests;

internal static class NativeFfiRuntimeProbe
{
    internal const string BootstrapExport = "acacia_node_find_by_id";

    private const string MissingStagedLibrary =
        "the runtime library is not staged beside the test assembly, which the " +
        "verifier step fast.managed-native-ffi publishes into " +
        "target/acacia-dev/managed-native-ffi";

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
                $"{MissingStagedLibrary}, and the main-program handle is zero");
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
                    $"{MissingStagedLibrary}, and the main program does not " +
                    $"export '{BootstrapExport}'");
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

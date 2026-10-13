using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

internal static class NativePluginFixture
{
    // Names the directory the verifier's fast.managed-native-ffi step staged
    // the plugin fixtures into; see Acacia.Engine.Tests.csproj.
    private const string StagedDirectoryOption = "Acacia.Engine.Tests.NativePluginDirectory";

    internal static bool TryPrepare(
        string capability,
        string fixtureName,
        string libraryName,
        out string libraryPath)
    {
        NativePluginPreparation? preparation = null;
        bool available = NativeFfiRequirement.Check(
            capability,
            () =>
            {
                preparation = ProbeAndBuild(
                    capability,
                    fixtureName,
                    libraryName);
                return preparation.Probe;
            });
        libraryPath = available
            ? preparation!.LibraryPath
                ?? throw new InvalidOperationException(
                    "available native plugin preparation has no library path")
            : string.Empty;
        return available;
    }

    private static NativePluginPreparation ProbeAndBuild(
        string capability,
        string fixtureName,
        string libraryName)
    {
        if (AppContext.GetData(StagedDirectoryOption) is string stagedDirectory)
        {
            string stagedPath = Path.Combine(
                stagedDirectory,
                PlatformLibraryFileName(libraryName));
            if (!File.Exists(stagedPath))
            {
                throw new InvalidOperationException(
                    $"ACACIA_NATIVE_PLUGIN_ARTIFACT_MISSING: {Quote(stagedPath)} " +
                    "does not exist; the fast.managed-native-ffi step stages it");
            }
            return Available(capability, stagedPath);
        }

        NativePluginLocation location = LocateFixture(fixtureName);
        if (location.SelectedDirectory is null)
        {
            return Unavailable(
                capability,
                NativeFfiProbeFailure.LibraryNotFound,
                null,
                location.AttemptedDirectories,
                "workspace native-plugin fixture was not found");
        }

        string targetRoot = Path.Combine(location.SelectedDirectory, "target");
        var startInfo = new ProcessStartInfo("cargo")
        {
            WorkingDirectory = location.SelectedDirectory,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
        };
        startInfo.ArgumentList.Add("build");
        startInfo.ArgumentList.Add("--target-dir");
        startInfo.ArgumentList.Add(targetRoot);
        // The library is read back below at the host-default <fixture>/target/debug
        // and dlopen'd in this process, so the build may not inherit a redirected
        // target directory or an injected cross-compilation target.
        startInfo.Environment.Remove("CARGO_TARGET_DIR");
        startInfo.Environment.Remove("CARGO_BUILD_TARGET");

        Process process;
        try
        {
            process = Process.Start(startInfo)
                ?? throw new InvalidOperationException(
                    "cargo build process did not start");
        }
        catch (Exception error)
        {
            return Unavailable(
                capability,
                NativeFfiProbeFailure.ProbeFailed,
                location.SelectedDirectory,
                location.AttemptedDirectories,
                $"starting cargo build threw {error.GetType().FullName}: {error.Message}");
        }

        using (process)
        {
            Task<string> stdout = process.StandardOutput.ReadToEndAsync();
            Task<string> stderr = process.StandardError.ReadToEndAsync();
            process.WaitForExit();
            string standardOutput = stdout.GetAwaiter().GetResult();
            string standardError = stderr.GetAwaiter().GetResult();
            if (process.ExitCode != 0)
            {
                throw new InvalidOperationException(
                    $"ACACIA_NATIVE_PLUGIN_BUILD_FAILED: cargo build for " +
                    $"'{fixtureName}' exited {process.ExitCode}; stdout=" +
                    $"{Quote(standardOutput)} stderr={Quote(standardError)}");
            }
        }

        string libraryPath = Path.Combine(
            targetRoot,
            "debug",
            PlatformLibraryFileName(libraryName));
        if (!File.Exists(libraryPath))
        {
            throw new InvalidOperationException(
                $"ACACIA_NATIVE_PLUGIN_ARTIFACT_MISSING: cargo reported success " +
                $"but {Quote(libraryPath)} does not exist");
        }

        return Available(capability, libraryPath);
    }

    private static NativePluginPreparation Available(
        string capability,
        string libraryPath) =>
        new(
            NativeFfiProbeResult.Available(
                capability,
                libraryPath,
                [libraryPath]),
            libraryPath);

    private static NativePluginPreparation Unavailable(
        string capability,
        NativeFfiProbeFailure failure,
        string? selectedPath,
        IEnumerable<string> attemptedPaths,
        string detail) =>
        new(
            NativeFfiProbeResult.Unavailable(
                failure,
                capability,
                selectedPath,
                attemptedPaths,
                null,
                detail),
            null);

    private static NativePluginLocation LocateFixture(string fixtureName)
    {
        var attempts = new List<string>();
        DirectoryInfo? cursor = new(AppContext.BaseDirectory);
        while (cursor is not null)
        {
            string candidate = Path.Combine(
                cursor.FullName,
                "crates",
                "acacia-dylib",
                "tests",
                "fixtures",
                fixtureName);
            attempts.Add(candidate);
            if (File.Exists(Path.Combine(candidate, "Cargo.toml")))
                return new NativePluginLocation(candidate, attempts);
            cursor = cursor.Parent;
        }
        return new NativePluginLocation(null, attempts);
    }

    private static string PlatformLibraryFileName(string crateName)
    {
        if (RuntimeInformation.IsOSPlatform(OSPlatform.Windows))
            return $"{crateName}.dll";
        if (RuntimeInformation.IsOSPlatform(OSPlatform.OSX))
            return $"lib{crateName}.dylib";
        return $"lib{crateName}.so";
    }

    private static string Quote(string value) =>
        $"'{value.Replace("\\", "\\\\", StringComparison.Ordinal)
            .Replace("'", "\\'", StringComparison.Ordinal)
            .Replace("\r", "\\r", StringComparison.Ordinal)
            .Replace("\n", "\\n", StringComparison.Ordinal)
            .Replace("\t", "\\t", StringComparison.Ordinal)
            .Replace("\0", "\\0", StringComparison.Ordinal)}'";

    private sealed record NativePluginLocation(
        string? SelectedDirectory,
        IReadOnlyList<string> AttemptedDirectories);

    private sealed record NativePluginPreparation(
        NativeFfiProbeResult Probe,
        string? LibraryPath);
}

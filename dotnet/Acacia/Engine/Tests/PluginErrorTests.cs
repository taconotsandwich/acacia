// End-to-end test for reading a native plugin's thread-local error message.
//
// Proves that after a Rust plugin's `extern "C"` fn fails and records a
// message via `acacia_dylib::set_last_error`, the C# side can read it back
// through `PluginError.GetLastError`. The fixture is the `error-plugin`
// cdylib under crates/acacia-dylib/tests/fixtures/error-plugin (manifest
// name `error_plugin`), whose `trigger_error() -> i32` sets
// "error-plugin failure: boom" and returns -1.
//
// Mirrors the cargo-build-the-fixture pattern in NativePluginPInvokeTests
// and the "skip gracefully when the native toolchain is unavailable"
// philosophy in CollectionsFfiAvailability.cs.

using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class PluginErrorTests
{
    private const string PluginName = "error_plugin";

    // The import lives in this test assembly, NOT in Acacia.Engine.
    // `NativeLibrary.SetDllImportResolver` is per-assembly, so the engine's
    // own resolver does not cover this declaration -- the test must call
    // `EnsureInstalledFor(thisAssembly)` for it to resolve.
    [LibraryImport(PluginName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int trigger_error();

    [Fact]
    public void GetLastError_AfterFailedPluginCall_ReturnsPluginMessage()
    {
        string? fixtureDir = LocateFixtureDir();
        if (fixtureDir == null)
        {
            // Workspace fixture not found (e.g. running outside the repo
            // tree). Cannot run; skip gracefully rather than fail.
            Assert.True(true);
            return;
        }

        if (!TryBuildFixture(fixtureDir, out string buildError))
        {
            if (buildError.Length == 0)
            {
                // `cargo` is not on PATH -- the process could not start.
                // Skip gracefully (matches the FFI-availability philosophy).
                Assert.True(true);
                return;
            }

            // cargo ran but the build failed: the fixture should always
            // build, so this is a genuine failure.
            Assert.Fail(buildError);
            return;
        }

        string dylibPath = Path.Combine(fixtureDir, "target", "debug", DylibFileName(PluginName));
        Assert.True(File.Exists(dylibPath), $"expected plugin dylib at {dylibPath}");

        NativeLibraryResolver.RegisterPluginLibrary(PluginName, Path.Combine(fixtureDir, "missing-plugin.dylib"));
        Assert.Null(PluginError.GetLastError(PluginName));

        NativeLibraryResolver.RegisterPluginLibrary(PluginName, dylibPath);
        NativeLibraryResolver.EnsureInstalledFor(typeof(PluginErrorTests).Assembly);

        // The plugin's error message is thread-local: `trigger_error` and the
        // subsequent `GetLastError` MUST run on the same thread, so both stay
        // inline in this synchronous test body.
        Assert.Equal(-1, trigger_error());
        Assert.Equal("error-plugin failure: boom", PluginError.GetLastError(PluginName));
    }

    [Fact]
    public void GetLastError_StaticMainRegistrationWithoutRecordedError_ReturnsNull()
    {
        const string StaticPluginName = "static_plugin_without_error_export";

        NativeLibraryResolver.RegisterPluginLibrary(StaticPluginName, "@main");
        try
        {
            Assert.Null(PluginError.GetLastError(StaticPluginName));
        }
        finally
        {
            NativeLibraryResolver.UnregisterPluginLibrary(StaticPluginName);
        }
    }

    // Walks up from the test output directory until it finds the workspace
    // root that contains the error-plugin fixture. Returns null when not found.
    private static string? LocateFixtureDir()
    {
        var dir = new DirectoryInfo(AppContext.BaseDirectory);
        while (dir != null)
        {
            string candidate = Path.Combine(
                dir.FullName,
                "crates", "acacia-dylib", "tests", "fixtures", "error-plugin");
            if (File.Exists(Path.Combine(candidate, "Cargo.toml")))
                return candidate;

            dir = dir.Parent;
        }

        return null;
    }

    // Runs `cargo build` in the fixture directory. Returns true on success.
    // On failure, `error` is the captured stderr when the build ran but
    // failed, or empty when `cargo` could not be started at all.
    private static bool TryBuildFixture(string fixtureDir, out string error)
    {
        error = string.Empty;

        var psi = new ProcessStartInfo
        {
            FileName = "cargo",
            WorkingDirectory = fixtureDir,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
        };
        psi.ArgumentList.Add("build");

        Process? process;
        try
        {
            process = Process.Start(psi);
        }
        catch
        {
            // cargo not on PATH / cannot launch -> caller skips gracefully.
            return false;
        }

        if (process == null)
            return false;

        string stdout = process.StandardOutput.ReadToEnd();
        string stderr = process.StandardError.ReadToEnd();
        process.WaitForExit();

        if (process.ExitCode == 0)
            return true;

        error = $"cargo build failed for error-plugin fixture:\nstdout: {stdout}\nstderr: {stderr}";
        return false;
    }

    private static string DylibFileName(string crateName)
    {
        if (RuntimeInformation.IsOSPlatform(OSPlatform.Windows))
            return $"{crateName}.dll";
        if (RuntimeInformation.IsOSPlatform(OSPlatform.OSX))
            return $"lib{crateName}.dylib";
        return $"lib{crateName}.so";
    }
}

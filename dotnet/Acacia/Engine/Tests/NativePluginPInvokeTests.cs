// End-to-end P/Invoke integration test for native plugins.
//
// Proves that a C# native import declared in THIS (test) assembly resolves to
// a real Rust plugin cdylib through `NativeLibraryResolver` and returns the
// correct value. The fixture is the `test-plugin` cdylib under
// crates/acacia-dylib/tests/fixtures/test-plugin (manifest name
// `test_plugin`), which exports `add(i32, i32) -> i32` returning a + b.
//
// Mirrors the cargo-build-the-fixture pattern in
// crates/acacia-dylib/tests/phase_gate.rs (build_fixture) and the
// "skip gracefully when the native toolchain is unavailable" philosophy in
// CollectionsFfiAvailability.cs.

using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class NativePluginPInvokeTests
{
    private const string PluginName = "test_plugin";

    // The import lives in this test assembly, NOT in Acacia.Engine.
    // `NativeLibrary.SetDllImportResolver` is per-assembly, so the engine's
    // own resolver does not cover this declaration -- the test must call
    // `EnsureInstalledFor(thisAssembly)` for it to resolve. Production user
    // game/script assemblies need the same wiring, supplied via a
    // source-generated module initializer (C7 follow-up).
    [LibraryImport(PluginName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int add(int a, int b);

    [Fact]
    public void LibraryImport_IntoRustPlugin_ReturnsSum()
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

        NativeLibraryResolver.RegisterPluginLibrary(PluginName, dylibPath);
        NativeLibraryResolver.EnsureInstalledFor(typeof(NativePluginPInvokeTests).Assembly);

        Assert.Equal(5, add(2, 3));
    }

    [Fact]
    public void EnsureInstalledFor_IsIdempotent()
    {
        var assembly = typeof(NativePluginPInvokeTests).Assembly;

        // SetDllImportResolver throws if called twice for the same assembly;
        // EnsureInstalledFor must guard against that.
        NativeLibraryResolver.EnsureInstalledFor(assembly);
        NativeLibraryResolver.EnsureInstalledFor(assembly);
    }

    [Fact]
    public void EnsureInstalledFor_DoesNotRootCollectibleAssemblies()
    {
        WeakReference assembly = InstallResolverOnCollectibleAssembly();
        for (int attempt = 0; attempt < 10 && assembly.IsAlive; attempt++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
        }
        Assert.False(assembly.IsAlive);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference InstallResolverOnCollectibleAssembly()
    {
        var context = new AssemblyLoadContext(
            $"AcaciaResolverCollectibleTest{Guid.NewGuid():N}",
            isCollectible: true);
        Assembly assembly = context.LoadFromAssemblyPath(
            typeof(NativePluginPInvokeTests).Assembly.Location);
        NativeLibraryResolver.EnsureInstalledFor(assembly);
        var weakContext = new WeakReference(context);
        context.Unload();
        return weakContext;
    }

    // Walks up from the test output directory until it finds the workspace
    // root that contains the test-plugin fixture. Returns null when not found.
    private static string? LocateFixtureDir()
    {
        var dir = new DirectoryInfo(AppContext.BaseDirectory);
        while (dir != null)
        {
            string candidate = Path.Combine(
                dir.FullName,
                "crates", "acacia-dylib", "tests", "fixtures", "test-plugin");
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

        error = $"cargo build failed for test-plugin fixture:\nstdout: {stdout}\nstderr: {stderr}";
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

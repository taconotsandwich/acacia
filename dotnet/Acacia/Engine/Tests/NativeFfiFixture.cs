using System.IO;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

/// <summary>
/// Module initializer that loads the engine's <c>libacacia_runtime</c> dylib
/// (built by <c>cargo build -p acacia-runtime</c>) into the test host process
/// and routes the engine's <c>acacia_ffi</c> P/Invoke entries at the resulting
/// handle through <see cref="NativeLibraryResolver"/>. Without this fixture,
/// <c>testhost</c> has no acacia exports and every FFI-gated test short-
/// circuits via <c>if (!IsAvailable) return;</c>. With it, P/Invoke calls are
/// real and the gated scenarios exercise the navigation FFI end-to-end.
///
/// The fixture is deliberately fail-soft: if the dylib hasn't been built (a
/// fresh checkout where <c>cargo build</c> has not run yet), the handle stays
/// zero and the existing <see cref="TiledNavMeshFfiAvailability.IsAvailable"/>
/// probe still reports <c>false</c>, leaving the previous short-circuit
/// behaviour intact.
/// </summary>
internal static class NativeFfiFixture
{
    private static readonly object Gate = new();
    private static bool _initialised;
    private static IntPtr _loadedHandle;

    /// <summary>
    /// The handle of the loaded <c>libacacia_runtime</c> dylib, or
    /// <see cref="IntPtr.Zero"/> if the dylib could not be found / loaded.
    /// </summary>
    public static IntPtr LoadedHandle
    {
        get
        {
            EnsureLoaded();
            return _loadedHandle;
        }
    }

    [ModuleInitializer]
    public static void Init() => EnsureLoaded();

    private static void EnsureLoaded()
    {
        lock (Gate)
        {
            if (_initialised)
                return;
            _initialised = true;

            try
            {
                string? path = ResolveDylibPath();
                if (path == null || !File.Exists(path))
                    return;

                IntPtr handle = NativeLibrary.Load(path);
                if (handle == IntPtr.Zero)
                    return;

                // Probe an arbitrary FFI export to confirm the dylib actually
                // re-exports the navigation FFI. If the runtime was built
                // without scripting features this will fail; fall back to the
                // existing short-circuit behaviour.
                if (!NativeLibrary.TryGetExport(handle, "acacia_tiled_nav_create", out _))
                    return;

                NativeLibraryResolver.SetAcaciaFfiHandle(handle);
                _loadedHandle = handle;
            }
            catch
            {
                // Any failure leaves _loadedHandle at zero and the gated tests
                // fall back to skipping. We deliberately do not surface the
                // exception: a missing dylib must not break the rest of the
                // suite on a fresh checkout.
            }
        }
    }

    private static string? ResolveDylibPath()
    {
        // The test assembly lives at <repo>/dotnet/Acacia/Engine/Tests/bin/<config>/<tfm>/.
        // The cargo target/debug directory lives at <repo>/target/debug/. Walk
        // up from the assembly location to locate either target/debug or
        // target/release (prefer debug since the test setup builds debug).
        string? assemblyDir = Path.GetDirectoryName(
            typeof(NativeFfiFixture).Assembly.Location);
        if (string.IsNullOrEmpty(assemblyDir))
            return null;

        string fileName = PlatformDylibFileName();
        string? targetDir = LocateTargetDir(assemblyDir);
        if (targetDir == null)
            return null;

        foreach (string profile in new[] { "debug", "release" })
        {
            string candidate = Path.Combine(targetDir, profile, fileName);
            if (File.Exists(candidate))
                return candidate;
        }
        return null;
    }

    private static string? LocateTargetDir(string startDir)
    {
        DirectoryInfo? cursor = new DirectoryInfo(startDir);
        for (int i = 0; i < 12 && cursor != null; i++, cursor = cursor.Parent)
        {
            string candidate = Path.Combine(cursor.FullName, "target");
            if (Directory.Exists(candidate))
                return candidate;
        }
        return null;
    }

    private static string PlatformDylibFileName()
    {
        if (RuntimeInformation.IsOSPlatform(OSPlatform.Windows))
            return "acacia_runtime.dll";
        if (RuntimeInformation.IsOSPlatform(OSPlatform.OSX))
            return "libacacia_runtime.dylib";
        return "libacacia_runtime.so";
    }
}

using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine;

namespace Acacia.Engine.Tests;

/// <summary>
/// Module-load-time hook that lets the test process find and register
/// <c>libacacia_runtime.{dylib,so,dll}</c> as the source of <c>acacia_ffi</c> symbols.
/// Without this, every DllImport in <see cref="NativeMethods"/> resolves to the main
/// program handle (the <c>dotnet test</c> host binary), which contains no FFI symbols
/// and silently returns <see cref="IntPtr.Zero"/> for every export probe.
/// </summary>
/// <remarks>
/// <para>
/// Discovery walks upward from <c>AppContext.BaseDirectory</c> looking for a Cargo workspace
/// root (any directory containing both <c>Cargo.toml</c> and <c>target/</c>) and probes the
/// expected build profile subdirectories for the native library. Picks the most recently
/// built variant. When the library is found, it is registered with
/// <see cref="NativeLibraryResolver"/> under the name <c>"acacia_ffi"</c>; the resolver then
/// returns the loaded handle for every DllImport instead of falling back to the symbol-less
/// main program handle.
/// </para>
/// <para>
/// When the library is NOT found (a normal <c>dotnet test</c> in a process that did not
/// build <c>acacia-runtime</c> first), this bootstrapper is a quiet no-op. The
/// <see cref="TimelineFfiAvailability"/> / <see cref="CollectionsFfiAvailability"/> probes
/// then correctly report unavailable, and FFI-guarded tests early-out.
/// </para>
/// </remarks>
internal static class AcaciaFfiTestHost
{
    private const string LibraryName = "acacia_ffi";

    /// <summary>Path the bootstrapper registered, or null when no dylib was found.</summary>
    internal static string? RegisteredPath { get; private set; }

#pragma warning disable CA2255   // ModuleInitializer is the right tool here: this hook must
                                 // run before any test code resolves an FFI symbol, and it
                                 // owns its own no-op fallback when the library is absent.
    [ModuleInitializer]
    internal static void Bootstrap()
    {
        try
        {
            string? path = LocateRuntimeLibrary();
            if (path is null) return;
            NativeLibraryResolver.RegisterPluginLibrary(LibraryName, path);
            RegisteredPath = path;
        }
        catch
        {
            // Discovery failures must not abort the test runner. Tests that need FFI
            // already guard with the availability probe; if registration here fails, the
            // probe simply continues to report unavailable.
        }
    }
#pragma warning restore CA2255

    private static string? LocateRuntimeLibrary()
    {
        string libFileName = RuntimeFileName();

        // Walk upward from AppContext.BaseDirectory looking for a Cargo workspace root.
        DirectoryInfo? dir = new(AppContext.BaseDirectory);
        while (dir is not null)
        {
            string cargoToml = Path.Combine(dir.FullName, "Cargo.toml");
            string targetDir = Path.Combine(dir.FullName, "target");
            if (File.Exists(cargoToml) && Directory.Exists(targetDir))
            {
                string? hit = FindMostRecent(targetDir, libFileName);
                if (hit is not null) return hit;
            }
            dir = dir.Parent;
        }
        return null;
    }

    private static string RuntimeFileName()
    {
        if (RuntimeInformation.IsOSPlatform(OSPlatform.OSX)) return "libacacia_runtime.dylib";
        if (RuntimeInformation.IsOSPlatform(OSPlatform.Linux)) return "libacacia_runtime.so";
        if (RuntimeInformation.IsOSPlatform(OSPlatform.Windows)) return "acacia_runtime.dll";
        return "libacacia_runtime";  // generic fallback
    }

    private static string? FindMostRecent(string root, string fileName)
    {
        string? best = null;
        DateTime bestTime = DateTime.MinValue;

        // Limit the scan to the immediate subdirectories under `target/` (debug, release, etc.)
        // so we don't recurse through every artifact in `target/`.
        foreach (var profileDir in SafeEnumerateDirectories(root))
        {
            string candidate = Path.Combine(profileDir, fileName);
            if (!File.Exists(candidate)) continue;
            var lastWrite = File.GetLastWriteTimeUtc(candidate);
            if (lastWrite > bestTime)
            {
                bestTime = lastWrite;
                best = candidate;
            }
        }
        return best;
    }

    private static IEnumerable<string> SafeEnumerateDirectories(string root)
    {
        try { return Directory.EnumerateDirectories(root); }
        catch { return Array.Empty<string>(); }
    }
}

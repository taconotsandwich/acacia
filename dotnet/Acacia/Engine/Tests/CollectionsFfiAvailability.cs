using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

/// <summary>
/// Detects whether the <c>acacia_ffi</c> native library is loadable from the current process.
/// In a standalone <c>dotnet test</c> process the host has no FFI symbols, so collections
/// round-trip tests skip gracefully. The Phase 9 cross-crate integration suite runs the same
/// scenarios in a process where the FFI symbols are present.
/// </summary>
internal static class CollectionsFfiAvailability
{
    private static readonly Lazy<bool> Probe = new(DetectNativeAvailability);

    public static bool IsAvailable => Probe.Value;

    private static bool DetectNativeAvailability()
    {
        try
        {
            // The engine ships a DllImportResolver that maps "acacia_ffi" to the main program handle.
            // We probe by trying to look up a known export. The probe must not enter the function
            // body, since passing dummy arguments could segfault when symbols are resolved.
            IntPtr handle = NativeLibrary.GetMainProgramHandle();
            return NativeLibrary.TryGetExport(handle, "acacia_collections_spatial_map_new", out _);
        }
        catch
        {
            return false;
        }
    }
}

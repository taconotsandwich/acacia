using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

/// <summary>
/// Detects whether the <c>acacia_ffi</c> native library is loadable from the current process.
/// The <see cref="NativeFfiFixture"/> module initialiser tries to load
/// <c>libacacia_runtime</c> from the cargo target directory and installs the
/// handle on <see cref="NativeLibraryResolver"/>. When that load succeeds the
/// probe below reports <c>true</c> and the gated tests exercise the FFI
/// end-to-end. When the dylib is missing (e.g. a fresh checkout that has not
/// run <c>cargo build</c>) the probe stays <c>false</c> and the gated tests
/// short-circuit gracefully.
/// </summary>
internal static class CollectionsFfiAvailability
{
    private static readonly Lazy<bool> Probe = new(DetectNativeAvailability);

    public static bool IsAvailable => Probe.Value;

    private static bool DetectNativeAvailability()
    {
        try
        {
            // Probe the loaded runtime dylib first; fall back to the main
            // program handle so this remains true in hosts that link the FFI
            // statically (e.g. the editor playmode runtime).
            IntPtr handle = NativeFfiFixture.LoadedHandle;
            if (handle == IntPtr.Zero)
                handle = NativeLibrary.GetMainProgramHandle();
            return NativeLibrary.TryGetExport(handle, "acacia_collections_spatial_map_new", out _);
        }
        catch
        {
            return false;
        }
    }
}

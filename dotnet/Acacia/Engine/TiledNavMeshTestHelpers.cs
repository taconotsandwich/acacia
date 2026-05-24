using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Non-generated companion declarations for the tiled-navmesh test helper
/// exports (kept out of <c>NativeMethods.g.cs</c> so the bindgen generator
/// does not need to model test-only symbols). The symbols are only built
/// into the FFI when the <c>tiled_test_helpers</c> Cargo feature is enabled.
/// Look-up via the standard <c>acacia_ffi</c> name so the existing
/// <see cref="NativeLibraryResolver"/> routes them to the main program
/// handle.
/// </summary>
internal static partial class NativeMethods
{
    /// <summary>
    /// Bake a 10x10 walkable grid tile at the requested tile coordinate and
    /// return a pointer to ATIL-encoded bytes (length in <c>out_len</c>).
    /// The caller must free the buffer with
    /// <see cref="acacia_tiled_nav_free_test_bytes"/>. Returns
    /// <see cref="IntPtr.Zero"/> on failure.
    /// </summary>
    [DllImport("acacia_ffi", CallingConvention = CallingConvention.Cdecl)]
    internal static extern IntPtr acacia_tiled_nav_bake_test_grid_tile(int x, int z, IntPtr out_len);

    /// <summary>Free a buffer returned by <see cref="acacia_tiled_nav_bake_test_grid_tile"/>.</summary>
    [DllImport("acacia_ffi", CallingConvention = CallingConvention.Cdecl)]
    internal static extern void acacia_tiled_nav_free_test_bytes(IntPtr ptr, uint len);
}

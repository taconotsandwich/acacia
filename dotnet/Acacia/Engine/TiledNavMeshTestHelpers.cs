using System.Runtime.CompilerServices;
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
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial IntPtr acacia_tiled_nav_bake_test_grid_tile(int x, int z, IntPtr out_len);

    /// <summary>Free a buffer returned by <see cref="acacia_tiled_nav_bake_test_grid_tile"/>.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_tiled_nav_free_test_bytes(IntPtr ptr, uint len);

    /// <summary>
    /// Install a transient <c>World</c> with a default <c>NavigationWorld</c>
    /// resource and pin it on the calling thread's script world pointer.
    /// Returns an opaque handle that must be passed to
    /// <see cref="acacia_test_world_uninstall"/> when the test scope ends.
    /// Returns zero if a world is already pinned on this thread.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_world_install();

    /// <summary>
    /// Clear the script world pointer pinned by
    /// <see cref="acacia_test_world_install"/> and free the underlying world.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_world_uninstall(ulong handle);
}

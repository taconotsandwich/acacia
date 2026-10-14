using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

/// <summary>
/// Declarations for the native test fixture exports: the tiled-navmesh tile
/// bake helpers and the transient script world. The runtime library carries
/// them only when <c>acacia-runtime</c> is built with its
/// <c>test-fixtures</c> Cargo feature, which the native build steps for this
/// test project enable. Look-up goes through the standard <c>acacia_ffi</c>
/// name so <see cref="NativeLibraryResolver"/> routes it to the loaded
/// runtime.
/// </summary>
internal static partial class NativeTestFixtures
{
    // `NativeLibrary.SetDllImportResolver` is per-assembly, so the engine's
    // resolver does not cover imports declared in this test assembly. The
    // static constructor installs it before the first import resolves.
    static NativeTestFixtures()
    {
        NativeLibraryResolver.EnsureInstalledFor(typeof(NativeTestFixtures).Assembly);
    }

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

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_test_world_register_component(uint size, uint alignment);

    /// <summary>
    /// Clear the script world pointer pinned by
    /// <see cref="acacia_test_world_install"/> and free the underlying world.
    /// Returns zero, and frees nothing, for any handle other than the world
    /// this thread pinned.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_world_uninstall(ulong handle);
}

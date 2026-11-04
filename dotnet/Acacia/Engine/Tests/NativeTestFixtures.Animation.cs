using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

/// <summary>
/// Declarations for the animation test fixture exports: a native world whose animators run
/// the runtime's own code. Like the other fixtures they exist only in a runtime built with
/// the <c>test-fixtures</c> Cargo feature.
/// </summary>
internal static partial class NativeTestFixtures
{
    /// <summary>
    /// Pin a native world running the animation runtime on this thread. Returns an opaque
    /// handle for <see cref="acacia_test_animation_world_uninstall"/>, or zero if a world is
    /// already pinned.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_animation_world_install();

    /// <summary>
    /// Unpin and free a world from <see cref="acacia_test_animation_world_install"/>. Returns
    /// zero, and frees nothing, for any handle other than the world this thread pinned.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animation_world_uninstall(ulong handle);

    /// <summary>
    /// Load a one-shot forward sprite clip and write its 16-byte asset id to
    /// <paramref name="out_id"/>. Returns zero on failure.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animation_load_sprite_clip(uint frames, float seconds, nint out_id);

    /// <summary>
    /// Advance one sprite animator, named by its entity bits. Returns zero when the entity
    /// has none.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animator2d_tick(ulong entity, float seconds);
}

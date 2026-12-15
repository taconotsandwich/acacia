using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

/// <summary>
/// Declarations for the animation test fixture exports: a native app whose animators run
/// the runtime's own systems. Like the other fixtures they exist only in a runtime built with
/// the <c>test-fixtures</c> Cargo feature.
/// </summary>
internal static partial class NativeTestFixtures
{
    /// <summary>
    /// Pin a native app running the animation runtime on this thread. Returns an opaque
    /// handle for <see cref="acacia_test_animation_world_uninstall"/>, or zero if a world is
    /// already pinned.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_animation_world_install();

    /// <summary>
    /// Unpin and free an app from <see cref="acacia_test_animation_world_install"/>. Returns
    /// zero, and frees nothing, for any handle other than the app this thread pinned.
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
    /// Run one frame of the fixture app's systems. Returns zero, and runs nothing, for any
    /// handle other than the app this thread pinned.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animation_step(ulong handle, float seconds);

    /// <summary>Queue what script calls write, as a host does while its scripts run.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_test_animation_begin_script();

    /// <summary>Stop queueing and apply what the script queued.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_test_animation_end_script();

    /// <summary>Load a pose clip that plays once, tagged over its whole length. Returns zero on failure.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animation_load_pose_clip(
        float seconds,
        nint tag_ptr,
        int tag_len,
        nint out_id
    );

    /// <summary>Load a one-section montage of a clip for a slot. Returns zero on failure.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animation_load_montage(
        nint clip_id,
        nint slot_ptr,
        int slot_len,
        float seconds,
        nint out_id
    );

    /// <summary>Load a graph from a managed graph asset's runtime bytes. Returns zero on failure.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animation_load_graph(nint bytes, int len, nint out_id);

    /// <summary>
    /// Give an entity, named by its bits, a pose animator on a graph. Returns zero on failure.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animator3d_attach(ulong entity, nint graph_id);

    /// <summary>Catalog an asset of the named type whose content is nowhere, so loading it fails.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animation_catalog_unloadable(
        nint type_name,
        int type_name_len,
        nint out_id
    );
}

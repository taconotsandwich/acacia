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
    /// <see cref="acacia_nav3d_tiled_free_test_bytes"/>. Returns
    /// <see cref="IntPtr.Zero"/> on failure.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial IntPtr acacia_nav3d_tiled_bake_test_grid_tile(int x, int z, IntPtr out_len);

    /// <summary>Free a buffer returned by <see cref="acacia_nav3d_tiled_bake_test_grid_tile"/>.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_nav3d_tiled_free_test_bytes(IntPtr ptr, uint len);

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
    /// Assemble the camera renderers of the world <see cref="acacia_test_world_install"/> pinned, from a manifest
    /// of <paramref name="quality_levels"/> quality levels that change nothing.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_test_world_assemble_renderers(uint quality_levels);

    /// <summary>
    /// Drain every dropped GPU, readback, compute and runtime-mesh handle queued on the world
    /// <see cref="acacia_test_world_install"/> pinned, running the frame release systems.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_test_world_drain_dropped_handles();

    /// <summary>
    /// Clear the script world pointer pinned by
    /// <see cref="acacia_test_world_install"/> and free the underlying world.
    /// Returns zero, and frees nothing, for any handle other than the world
    /// this thread pinned.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_world_uninstall(ulong handle);

    /// <summary>
    /// Load a zone profile document into the asset server of the world <see cref="acacia_test_world_install"/>
    /// pinned, under a new id the catalog lists as a zone profile, and write that id to <paramref name="out_id"/>.
    /// Returns zero, with the native last error set, when the document does not load.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_world_load_zone_profile(nint bytes, int len, nint out_id);

    /// <summary>
    /// Load a float curve document into the asset server of the world <see cref="acacia_test_world_install"/>
    /// pinned, under a new id the catalog lists as a float curve, and write that id to <paramref name="out_id"/>.
    /// Returns zero, with the native last error set, when the document does not load.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_world_load_float_curve(nint bytes, int len, nint out_id);

    /// <summary>
    /// Fail the way an audio call fails with a sample engine error of the variant <paramref name="code"/>
    /// names. A code no variant has fails as a refused argument, which is not an audio error.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_test_audio_error(byte code);

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_tween_audio_voice();

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_test_tween_native_output_failure();

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_test_tween_host_dispatch(IntPtr callback);

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_tween_camera_create(byte kind);

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_tween_camera_resize(uint width, uint height);

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial float acacia_test_tween_camera_zoom(ulong entity);

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_tween_material_install(byte material);

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_tween_material_property_key(byte index);

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_tween_material_change(ulong entity, byte change);

    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_tween_material_override_present(ulong entity, byte index);

    // Declarations for the animation test fixture exports: a native app whose animators run
    // the runtime's own systems. Like the other fixtures they exist only in a runtime built with
    // the <c>test-fixtures</c> Cargo feature.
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

    /// <summary>Load a pose clip that plays once, tagged over its whole length. Returns zero on failure.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animation_load_pose_clip(
        float seconds,
        nint tag_ptr,
        int tag_len,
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

    /// <summary>
    /// Give an entity, named by its bits, the loaded morph targets <c>Blink</c> and <c>Smile</c>. Returns
    /// zero on failure.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_blend_shapes_attach(ulong entity);

    /// <summary>
    /// Give an entity, named by its bits, a 2D animator on a graph with one parameter of each kind.
    /// Returns zero on failure.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_animator2d_attach(ulong entity);

    /// <summary>
    /// Pin a world whose save store keeps its keys in memory, refusing every write and delete when
    /// <paramref name="refuse_writes"/> is non-zero. Returns an opaque handle for
    /// <see cref="acacia_test_persistence_world_uninstall"/>, or zero if a world is already pinned.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_persistence_world_install(byte refuse_writes);

    /// <summary>
    /// Wait until the pinned store's worker has run every operation started so far. Returns zero
    /// on failure.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_persistence_flush();

    /// <summary>
    /// Unpin and free a world from <see cref="acacia_test_persistence_world_install"/> and drop every
    /// save operation handle. Returns zero, and frees nothing, for any other handle.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_persistence_world_uninstall(ulong handle);

    /// <summary>
    /// Give the pinned world what a window backend gives it: the window list, the input frames
    /// and the command queue. Returns zero when no world is pinned.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_window_backend_install();

    /// <summary>
    /// Take the pinned world's window commands as a backend does after a frame and answer the
    /// clipboard ones: 0 refuses each, 1 serves each from a clipboard that keeps what writes hand
    /// it, and 2 takes focus from the window that asked instead. Returns how many clipboard
    /// commands it took, or -1 on failure.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_test_window_backend_serve_clipboard(byte answer);

    /// <summary>Enable or disable native file dialogs in the pinned test world.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_window_backend_enable_file_dialogs(byte enabled);

    /// <summary>Answer the open file dialog on <paramref name="window_id"/> in the pinned test world.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_test_window_backend_answer_file_dialog(
        ulong window_id,
        byte kind,
        IntPtr payload_ptr,
        int payload_len
    );

    /// <summary>Drain SetKeepScreenAwake commands in the pinned test world and record applied state.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_test_window_backend_serve_keep_screen_awake(byte supported);

    /// <summary>
    /// Report a screen for a window of the pinned test world as a phone's backend does: its safe area,
    /// <paramref name="cutout_count"/> display cutouts, and how the screen is turned, 0 to 3 as
    /// <c>acacia_window_get_orientation_by_id</c> writes it or 255 for a platform that does not say. Returns zero
    /// on failure.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_window_backend_report_screen(
        ulong window_id,
        IntPtr safe_area,
        IntPtr cutouts,
        int cutout_count,
        byte orientation
    );

    /// <summary>
    /// Drain SetAllowedOrientations commands in the pinned test world and record the applied set: the one asked
    /// for when <paramref name="supported"/> is not zero, every orientation otherwise.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_test_window_backend_serve_allowed_orientations(byte supported);

    /// <summary>Remove the WindowIcons resolver from the pinned test world.</summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_window_backend_disable_icon_resolver();

    /// <summary>
    /// Ensure the pinned test world holds compute and texture registries and register a compute
    /// shader with kernel <c>main</c>, sampled texture <c>source</c> (binding 0) and
    /// <c>Rgba16Float</c> storage texture <c>target</c> (binding 1). Returns 0 on failure.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_compute_shader_install();

    /// <summary>
    /// Create a 4x4 render texture entry with <paramref name="format"/> and
    /// <paramref name="sample_count"/> in the pinned test world. Returns 0 on failure.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_compute_render_texture_create(byte format, uint sample_count);

    /// <summary>
    /// Pin a native app with <c>GpuPlugin</c> (in-memory RHI device) and <c>GpuComputePlugin</c>
    /// on this thread. Returns an opaque handle, or zero if a world is already pinned.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_test_compute_readback_world_install();

    /// <summary>
    /// Unpin and free an app from <see cref="acacia_test_compute_readback_world_install"/>.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_compute_readback_world_uninstall(ulong handle);

    /// <summary>
    /// Run one frame of the pinned compute-readback app (rendered when <paramref name="unrendered"/> is 0,
    /// update-only plus <c>end_unrendered_frame</c> otherwise).
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_test_compute_readback_step(ulong handle, byte unrendered);

    /// <summary>
    /// Allocate the GPU target of <paramref name="runtime_render_texture_handle"/> if needed and upload
    /// tightly packed pixel bytes into it.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_test_compute_readback_fill_texture(
        ulong runtime_render_texture_handle,
        nint pixels,
        int len
    );
}

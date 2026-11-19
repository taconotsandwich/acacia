using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static partial class NativeMethods
{
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_play(ulong asset_handle, IntPtr options, IntPtr spatializer_ptr, uint spatializer_len, IntPtr preset, IntPtr markers_ptr, uint markers_len, IntPtr concurrency, IntPtr mix_matrix, IntPtr ambisonic, IntPtr curve_ptr, uint curve_len, IntPtr out_voice_id);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_play_at(ulong asset_handle, Vec3 position, IntPtr options, IntPtr spatializer_ptr, uint spatializer_len, IntPtr preset, IntPtr markers_ptr, uint markers_len, IntPtr concurrency, IntPtr mix_matrix, IntPtr ambisonic, IntPtr curve_ptr, uint curve_len, IntPtr out_voice_id);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_play_at_2d(ulong asset_handle, Vec2 position, IntPtr options, IntPtr spatializer_ptr, uint spatializer_len, IntPtr preset, IntPtr markers_ptr, uint markers_len, IntPtr concurrency, IntPtr mix_matrix, IntPtr ambisonic, IntPtr curve_ptr, uint curve_len, IntPtr out_voice_id);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source3d_add(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source3d_play(Entity entity, ulong asset_handle, IntPtr options, IntPtr spatializer_ptr, uint spatializer_len, IntPtr preset, IntPtr markers_ptr, uint markers_len, IntPtr concurrency, IntPtr mix_matrix, IntPtr ambisonic, IntPtr curve_ptr, uint curve_len, IntPtr out_voice_id);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source3d_set_sound(Entity entity, ulong asset_handle);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source3d_clear_sound(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_audio_source3d_has_sound(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source3d_pause_all(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source3d_resume_all(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source2d_add(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source2d_play(Entity entity, ulong asset_handle, IntPtr options, IntPtr spatializer_ptr, uint spatializer_len, IntPtr preset, IntPtr markers_ptr, uint markers_len, IntPtr concurrency, IntPtr mix_matrix, IntPtr ambisonic, IntPtr curve_ptr, uint curve_len, IntPtr out_voice_id);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source2d_set_sound(Entity entity, ulong asset_handle);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source2d_clear_sound(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_audio_source2d_has_sound(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source2d_pause_all(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_source2d_resume_all(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_voice_set_pan(uint voice_id, float pan);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial float acacia_audio_voice_get_pan(uint voice_id);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_audio_voice_get_state(uint voice_id);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_audio_mixer_set_bus_paused(uint bus_id, byte paused);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_audio_mixer_get_bus_paused(uint bus_id);
}

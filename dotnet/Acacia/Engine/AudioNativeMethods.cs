using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static partial class NativeMethods
{
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_play(ulong asset_handle, IntPtr options, IntPtr out_voice_id);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_play_at(ulong asset_handle, Vec3 position, IntPtr options, IntPtr out_voice_id);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_play_at_2d(ulong asset_handle, Vec2 position, IntPtr options, IntPtr out_voice_id);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source3d_add(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source3d_play(Entity entity, ulong asset_handle, IntPtr options, IntPtr out_voice_id);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source3d_set_sound(Entity entity, ulong asset_handle);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source3d_clear_sound(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte acacia_audio_source3d_has_sound(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source3d_pause_all(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source3d_resume_all(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source2d_add(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source2d_play(Entity entity, ulong asset_handle, IntPtr options, IntPtr out_voice_id);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source2d_set_sound(Entity entity, ulong asset_handle);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source2d_clear_sound(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte acacia_audio_source2d_has_sound(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source2d_pause_all(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_source2d_resume_all(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_voice_set_pan(uint voice_id, float pan);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern float acacia_audio_voice_get_pan(uint voice_id);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte acacia_audio_voice_get_state(uint voice_id);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_audio_mixer_set_bus_paused(uint bus_id, byte paused);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte acacia_audio_mixer_get_bus_paused(uint bus_id);
}

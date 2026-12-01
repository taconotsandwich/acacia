using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static partial class NativeMethods
{
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_read_snapshot(
        uint abiVersion,
        ulong surface,
        IntPtr outSnapshot);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_video_snapshot_message(IntPtr buf, int bufLen);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_play(ulong surface);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_pause(ulong surface);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_stop(ulong surface);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_seek(ulong surface, double seconds);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_looping(ulong surface, byte looping);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_speed(ulong surface, float speed);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_volume(ulong surface, float volume);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_muted(ulong surface, byte muted);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_audio_enabled(ulong surface, byte enabled);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_audio_bus(ulong surface, uint bus);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_audio_priority(ulong surface, byte priority);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_fit(ulong surface, byte fit);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_alignment(ulong surface, float x, float y);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_poster_when_stopped(
        ulong surface,
        byte posterWhenStopped);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_poster(ulong surface, IntPtr path, int pathLen);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_error_poster(
        ulong surface,
        IntPtr path,
        int pathLen);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_set_source(ulong surface, IntPtr src, int srcLen);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_clear_source(ulong surface);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_video_surface_token(ulong entity, IntPtr id, int idLen);
}

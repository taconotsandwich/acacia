using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static partial class NativeMethods
{
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_player_get(Entity entity, IntPtr @out);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_player_set(Entity entity, IntPtr data);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_player_set_clip(Entity entity, ulong assetHandle);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_player_clear_clip(Entity entity);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_player_seek(Entity entity, double seconds);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_video_player_seek_frame(Entity entity, uint frame);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_video_events_read(IntPtr outEvents, int outCapacity);
}

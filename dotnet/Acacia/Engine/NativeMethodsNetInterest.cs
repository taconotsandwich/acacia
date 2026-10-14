using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static partial class NativeMethods
{
    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_interest_view(ulong peer, byte spatial, float x, float y, float z, float radius);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_interest_track(Entity entity, float x, float y, float z, byte visibility);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_interest_untrack(Entity entity);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_interest_subscribe(ulong peer, Entity entity, byte subscribed);
}

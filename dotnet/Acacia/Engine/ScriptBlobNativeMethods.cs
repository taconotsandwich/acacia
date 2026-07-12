using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static partial class NativeMethods
{
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_script_report_engine_access_fatal(
        ulong entityBits,
        ulong scriptTypeId,
        uint violation,
        IntPtr messagePtr,
        int messageLen);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_script_overlay_begin();

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_script_overlay_end();

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_collect_handles(
        Entity entity,
        IntPtr outHandles,
        int capacity,
        out int outCount);
}

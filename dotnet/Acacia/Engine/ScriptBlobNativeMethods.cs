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

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_fixed_blob_generation_address(out ulong outAddress);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_fixed_blob_lookup(
        Entity entity,
        ScriptTypeId typeId,
        ulong attachmentIdentity,
        out ulong outAddress,
        out uint outLen,
        out ulong outGeneration);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial StatusCode acacia_script_fixed_fields_publish(
        ulong* records,
        uint recordCount);
}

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

#if !ACACIA_BROWSER
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_fixed_arena_page_address(
        ushort page,
        out ulong outAddress);
#endif

#if ACACIA_BROWSER
    [LibraryImport("acacia_web_bridge")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_web_fixed_arena_read(
        ushort page,
        ushort wordOffset,
        uint expectedGeneration,
        uint sliceOffset,
        byte* destination,
        uint sliceLen);

    [LibraryImport("acacia_web_bridge")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_web_fixed_arena_write(
        ushort page,
        ushort wordOffset,
        uint expectedGeneration,
        uint sliceOffset,
        byte* source,
        uint sliceLen);
#endif

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_fixed_arena_slot_lookup(
        Entity entity,
        ScriptTypeId typeId,
        ulong attachmentIdentity,
        out ushort outPage,
        out ushort outWordOffset,
        out uint outLen,
        out uint outGeneration);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial StatusCode acacia_script_fixed_fields_publish(
        ulong* words,
        uint wordCount);
}

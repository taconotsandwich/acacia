using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// A raw view onto a script instance's ECS-backed field blob, returned by
/// <c>acacia_script_get_blob_ptr</c>. Mirrors the Rust <c>FfiScriptBlobView</c>
/// (<c>#[repr(C)] { base: *mut u8, len: u32, epoch: u64 }</c>). Sequential
/// layout with natural padding keeps the two sides byte-compatible on both
/// 64-bit (Base@0, Len@8, Epoch@16) and 32-bit (Base@0, Len@4, Epoch@8) targets.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct ScriptBlobView
{
    /// <summary>Base pointer of the blob region, or <see cref="IntPtr.Zero"/> on error.</summary>
    public IntPtr Base;

    /// <summary>Byte length of the blob region (the aligned total blob size).</summary>
    public uint Len;

    /// <summary>The world's structural epoch at the moment the pointer was taken.</summary>
    public ulong Epoch;
}

internal static partial class NativeMethods
{
    /// <summary>
    /// Fetch the base pointer, byte length, and structural epoch of a script
    /// instance's ECS-backed field blob in a single call. Returns
    /// <see cref="StatusCode.Ok"/> and fills <paramref name="view"/> on success;
    /// on any failure the view is zeroed and a non-Ok status is returned.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_get_blob_ptr(
        Entity entity,
        ScriptTypeId typeId,
        out ScriptBlobView view);

    /// <summary>
    /// The ambient world's structural epoch, or <c>0</c> when no world is bound
    /// on the current thread. Advances whenever component storage may have moved.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_world_structural_epoch();

    /// <summary>
    /// Read the change stamp of one variable-size (dynamic) serialized field on a
    /// script instance -- the cheap probe a woven string field polls before it
    /// re-materialises the field's bytes into a <c>string</c>. Fills
    /// <paramref name="outVersion"/> and returns <see cref="StatusCode.Ok"/>; an
    /// attached script with no stored value for the field yields the reserved
    /// <c>0</c> stamp. A non-Ok status (the node is dead, or the script is not
    /// attached) leaves <paramref name="outVersion"/> unset and is surfaced as an
    /// <see cref="EngineAccessException"/> like the blob accessors.
    /// <paramref name="fieldNamePtr"/> is UTF-8 (not NUL-terminated) of
    /// <paramref name="fieldNameLen"/> bytes.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_get_dynamic_field_version(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        out ulong outVersion);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_commit_aggregate_root_fields(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr transactionPtr,
        int transactionLen);

    /// <summary>
    /// Read the element count of a woven single-dimension array field. Fills
    /// <paramref name="outLen"/> with the count, or <c>-1</c> when the array is
    /// null (no value stored, or a stored null-collection payload), which the woven
    /// <c>arr.Length</c> accessor maps to a <see cref="NullReferenceException"/>. A
    /// non-Ok status (dead node, detached script) is a hard access failure surfaced
    /// as an <see cref="EngineAccessException"/>. <paramref name="fieldNamePtr"/> is
    /// UTF-8 (not NUL-terminated) of <paramref name="fieldNameLen"/> bytes.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_get_array_length(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        out int outLen);

    /// <summary>
    /// Copy one element of a woven single-dimension array field out of native
    /// storage (the two-call count-then-fill contract). The element's serialized
    /// byte length is written to <paramref name="outLen"/>; when
    /// <paramref name="outBuf"/> is null or <paramref name="bufLen"/> is too small
    /// no bytes are copied, so the caller can size then re-call. A null array
    /// yields <see cref="StatusCode.ComponentNotFound"/> (managed
    /// <see cref="NullReferenceException"/>); an out-of-range index yields
    /// <see cref="StatusCode.InvalidArgument"/> (managed
    /// <see cref="IndexOutOfRangeException"/>). <paramref name="elementTag"/> is the
    /// element's dynamic tag, needed to walk variable-width (string) elements.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_get_array_element(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        int index,
        byte elementTag,
        IntPtr outBuf,
        int bufLen,
        out int outLen);

    /// <summary>
    /// Overwrite one element of a woven single-dimension array field in place with
    /// the already-encoded <paramref name="dataPtr"/> bytes, restamping the field's
    /// change stamp. The element count is unchanged: resizing goes through a
    /// whole-array assignment (<c>acacia_script_set_dynamic_field</c>). A null array
    /// yields <see cref="StatusCode.ComponentNotFound"/>; an out-of-range index or a
    /// malformed replacement yields <see cref="StatusCode.InvalidArgument"/>.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_set_array_element(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        int index,
        byte elementTag,
        IntPtr dataPtr,
        int dataLen);

    /// <summary>
    /// Insert one already-encoded element into a woven <c>List&lt;T&gt;</c> field,
    /// growing the list by one and restamping the field. <paramref name="index"/>
    /// is the insertion position in <c>0..=count</c>, or <c>-1</c> to append (the
    /// single-call form <c>List&lt;T&gt;.Add</c> uses). A null list yields
    /// <see cref="StatusCode.ComponentNotFound"/> (managed
    /// <see cref="NullReferenceException"/>); an out-of-range index or an ill-formed
    /// element yields <see cref="StatusCode.InvalidArgument"/>.
    /// <paramref name="fieldNamePtr"/> is UTF-8 (not NUL-terminated) of
    /// <paramref name="fieldNameLen"/> bytes; <paramref name="dataPtr"/> points at
    /// the element's serialized bytes (or is null when <paramref name="dataLen"/>
    /// is 0).
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_list_insert_element(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        int index,
        byte elementTag,
        IntPtr dataPtr,
        int dataLen);

    /// <summary>
    /// Remove element <paramref name="index"/> from a woven <c>List&lt;T&gt;</c>
    /// field, shrinking the list by one and restamping the field. A null list
    /// yields <see cref="StatusCode.ComponentNotFound"/>; an out-of-range index
    /// (outside <c>0..count</c>) yields <see cref="StatusCode.InvalidArgument"/>.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_list_remove_element(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        int index,
        byte elementTag);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_dictionary_get_count(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte keyTag,
        byte valueTag,
        out int outCount);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_dictionary_try_get(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte keyTag,
        byte valueTag,
        IntPtr keyPtr,
        int keyLen,
        IntPtr outBuf,
        int bufLen,
        out int outLen,
        out byte outFound);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_dictionary_upsert(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte keyTag,
        byte valueTag,
        IntPtr keyPtr,
        int keyLen,
        IntPtr valuePtr,
        int valueLen,
        byte addOnly,
        out byte outInserted);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_dictionary_remove(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte keyTag,
        byte valueTag,
        IntPtr keyPtr,
        int keyLen,
        out byte outRemoved);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_dictionary_get_entry(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte keyTag,
        byte valueTag,
        int index,
        IntPtr outKey,
        int keyBufLen,
        out int outKeyLen,
        IntPtr outValue,
        int valueBufLen,
        out int outValueLen);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_dictionary_clear(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte keyTag,
        byte valueTag);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_hash_set_get_count(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte elementTag,
        out int outCount);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_hash_set_contains(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte elementTag,
        IntPtr elementPtr,
        int elementLen,
        out byte outContains);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_hash_set_add(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte elementTag,
        IntPtr elementPtr,
        int elementLen,
        out byte outAdded);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_hash_set_remove(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte elementTag,
        IntPtr elementPtr,
        int elementLen,
        out byte outRemoved);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_hash_set_get_element(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte elementTag,
        int index,
        IntPtr outBuf,
        int bufLen,
        out int outLen);

    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_hash_set_clear(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLen,
        byte elementTag);

    /// <summary>
    /// Report an engine-access fatal (a script touched engine state it must not)
    /// to the native fatal channel. The native runtime records the violation and
    /// halts the world on the next dispatch step: editor play mode stops; a
    /// standalone runtime aborts loudly. <paramref name="messagePtr"/> is a UTF-8
    /// message (not NUL-terminated) of <paramref name="messageLen"/> bytes, copied
    /// by the callee; a null pointer or non-positive length records an empty
    /// message. <paramref name="violation"/> is an
    /// <see cref="EngineAccessViolation"/> discriminant.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_script_report_engine_access_fatal(
        ulong entityBits,
        ulong scriptTypeId,
        uint violation,
        IntPtr messagePtr,
        int messageLen);

    /// <summary>
    /// Begin a per-script command overlay. The batched dispatch loop brackets
    /// every Start/Update/FixedUpdate/LateUpdate callback with an overlay so a
    /// throwing script cannot leak half-built deferred commands into a
    /// sibling's overlay. Must be balanced with
    /// <see cref="acacia_script_overlay_end"/>.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_script_overlay_begin();

    /// <summary>
    /// End the current per-script command overlay, committing its commands to
    /// the deferred frame queue.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_script_overlay_end();

    /// <summary>
    /// Collect the managed GC handles of every live script instance attached to
    /// <paramref name="entity"/>, in dispatch order (<c>(execution_order,
    /// registration index)</c>). This is the authoritative "which scripts are on
    /// this entity" query: each handle is read straight from the script's
    /// ECS-backed <c>ScriptSlot</c>, the same binding dispatch and teardown use,
    /// so there is no parallel managed map that can go stale.
    ///
    /// Two-call contract: pass <paramref name="outHandles"/> = <see cref="IntPtr.Zero"/>
    /// (or a too-small <paramref name="capacity"/>) to learn the count via
    /// <paramref name="outCount"/>, then re-call with a buffer of at least that
    /// many <c>ulong</c> slots. On success the first <c>min(count, capacity)</c>
    /// handles are written and the total is returned in <paramref name="outCount"/>.
    /// Any failure (dead entity, or no world bound on the current thread) leaves
    /// <paramref name="outCount"/> zeroed and returns a non-Ok status.
    /// </summary>
    [LibraryImport(BindgenLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_script_collect_handles(
        Entity entity,
        IntPtr outHandles,
        int capacity,
        out int outCount);
}

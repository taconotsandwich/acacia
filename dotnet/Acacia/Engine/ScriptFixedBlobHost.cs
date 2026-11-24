namespace Acacia.Engine;

/// <summary>
/// Hands script owner caches the native blobs that hold script fixed-size fields,
/// and records the fields managed code wrote in place.
/// </summary>
internal interface IScriptFixedBlobHost
{
    /// <summary>
    /// The process-wide blob generation. A blob address stays valid while the
    /// generation still equals the one read with it.
    /// </summary>
    ulong Generation { get; }

    /// <summary>
    /// Looks up the blob of one exact script attachment. Returns
    /// <see cref="StatusCode.EntityDead"/> or <see cref="StatusCode.ScriptNotFound"/>
    /// when the attachment is gone, and <see cref="StatusCode.InvalidHandle"/>
    /// when another attachment replaced it.
    /// </summary>
    StatusCode Lookup(ScriptOwnerKey owner, out ScriptFixedBlob blob);

    /// <summary>
    /// Records written fields, <see cref="ScriptOwnerCache.FixedFieldPublishRecordWords"/>
    /// words per field. Throws <see cref="ScriptDispatchFatalException"/> when the
    /// host rejects them.
    /// </summary>
    void Publish(ReadOnlySpan<ulong> records);
}

internal sealed unsafe class NativeScriptFixedBlobHost : IScriptFixedBlobHost
{
    private ulong* _generation;

    private NativeScriptFixedBlobHost()
    {
    }

    internal static NativeScriptFixedBlobHost Instance { get; } = new();

    public ulong Generation
    {
        get
        {
            // Resolved on first use, not at type load: test processes run without
            // the native library until a test actually crosses into it.
            ulong* generation = _generation;
            if (generation == null)
                _generation = generation = ResolveGeneration();
            return Volatile.Read(ref *generation);
        }
    }

    public StatusCode Lookup(ScriptOwnerKey owner, out ScriptFixedBlob blob)
    {
        StatusCode status = NativeMethods.acacia_script_fixed_blob_lookup(
            new Entity { Bits = owner.EntityBits },
            new ScriptTypeId { Id = owner.TypeId },
            owner.TableOwnerId,
            out ulong address,
            out uint length,
            out ulong generation);
        if (status is not (StatusCode.Ok or StatusCode.EntityDead or
            StatusCode.ScriptNotFound or StatusCode.InvalidHandle))
        {
            throw new ScriptDispatchFatalException(
                NativeErrors.Describe("Script fixed-field blob lookup failed", status));
        }
        blob = status == StatusCode.Ok
            ? new ScriptFixedBlob(address, length, generation)
            : default;
        return status;
    }

    public void Publish(ReadOnlySpan<ulong> records)
    {
        if (records.Length % ScriptOwnerCache.FixedFieldPublishRecordWords != 0)
            throw new ArgumentException("Publish records must be whole records.", nameof(records));
        uint count = checked((uint)(records.Length / ScriptOwnerCache.FixedFieldPublishRecordWords));
        StatusCode status;
        fixed (ulong* pointer = records)
            status = NativeMethods.acacia_script_fixed_fields_publish(pointer, count);
        if (status != StatusCode.Ok)
        {
            throw new ScriptDispatchFatalException(
                NativeErrors.Describe("Script fixed-field publish failed", status));
        }
    }

    private static ulong* ResolveGeneration()
    {
        StatusCode status = NativeMethods.acacia_script_fixed_blob_generation_address(
            out ulong address);
        if (status != StatusCode.Ok || address == 0)
        {
            throw new ScriptDispatchFatalException(
                NativeErrors.Describe("Script fixed-field blob generation is unavailable", status));
        }
        return (ulong*)address;
    }
}

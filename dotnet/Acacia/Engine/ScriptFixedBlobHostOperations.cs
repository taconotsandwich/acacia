namespace Acacia.Engine;

internal static unsafe class ScriptFixedBlobHostOperations
{
    internal static StatusCode Lookup(ScriptOwnerKey owner, out ScriptFixedBlob blob)
    {
        ushort page = 0;
        ushort wordOffset = 0;
        uint length = 0;
        uint generation = 0;
        StatusCode status = NativeMethods.acacia_script_fixed_arena_slot_lookup(
            new Entity { Bits = owner.EntityBits },
            new ScriptTypeId { Id = owner.TypeId },
            owner.TableOwnerId,
            (IntPtr)(&page),
            (IntPtr)(&wordOffset),
            (IntPtr)(&length),
            (IntPtr)(&generation)
        );
        if (
            status
            is not (StatusCode.Ok or StatusCode.EntityDead or StatusCode.ScriptNotFound or StatusCode.InvalidHandle)
        )
        {
            throw new ScriptDispatchFatalException(
                NativeErrors.Describe("Script fixed-field arena slot lookup failed", status)
            );
        }
        blob = status == StatusCode.Ok ? new ScriptFixedBlob(page, wordOffset, length, generation) : default;
        return status;
    }

    internal static void Publish(ReadOnlySpan<ulong> records)
    {
        if (records.Length % ScriptOwnerCache.FixedFieldPublishRecordWords != 0)
            throw new ArgumentException("Publish records must be whole records.", nameof(records));
        uint wordCount = checked((uint)records.Length);
        StatusCode status;
        fixed (ulong* pointer = records)
            status = NativeMethods.acacia_script_fixed_fields_publish((IntPtr)pointer, wordCount);
        if (status != StatusCode.Ok)
        {
            throw new ScriptDispatchFatalException(NativeErrors.Describe("Script fixed-field publish failed", status));
        }
    }
}

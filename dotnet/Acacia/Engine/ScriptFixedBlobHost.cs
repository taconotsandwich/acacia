namespace Acacia.Engine;

/// <summary>
/// Reads and writes live fixed-field slots inside the native arena and
/// records the fields managed code changed.
/// </summary>
internal interface IScriptFixedBlobHost
{
    /// <summary>
    /// Returns whether <paramref name="blob"/> still matches its live native
    /// arena slot header.
    /// </summary>
    bool IsLive(ScriptFixedBlob blob);

    /// <summary>
    /// Looks up the slot coordinates of one exact script attachment. Returns
    /// <see cref="StatusCode.EntityDead"/> or <see cref="StatusCode.ScriptNotFound"/>
    /// when the attachment is gone, and <see cref="StatusCode.InvalidHandle"/>
    /// when another attachment replaced it.
    /// </summary>
    StatusCode Lookup(ScriptOwnerKey owner, out ScriptFixedBlob blob);

    /// <summary>
    /// Copies <paramref name="destination"/> bytes from <paramref name="blob"/>
    /// at <paramref name="offset"/> if its generation is still live.
    /// </summary>
    bool TryRead(ScriptFixedBlob blob, int offset, Span<byte> destination);

    /// <summary>
    /// Copies <paramref name="source"/> bytes into <paramref name="blob"/> at
    /// <paramref name="offset"/> if its generation is still live.
    /// </summary>
    bool TryWrite(ScriptFixedBlob blob, int offset, ReadOnlySpan<byte> source);

    /// <summary>
    /// Records written fields, <see cref="ScriptOwnerCache.FixedFieldPublishRecordWords"/>
    /// words per field. Throws <see cref="ScriptDispatchFatalException"/> when the
    /// host rejects them.
    /// </summary>
    void Publish(ReadOnlySpan<ulong> records);
}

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
            (IntPtr)(&generation));
        if (status is not (StatusCode.Ok or StatusCode.EntityDead or
            StatusCode.ScriptNotFound or StatusCode.InvalidHandle))
        {
            throw new ScriptDispatchFatalException(
                NativeErrors.Describe("Script fixed-field arena slot lookup failed", status));
        }
        blob = status == StatusCode.Ok
            ? new ScriptFixedBlob(page, wordOffset, length, generation)
            : default;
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
            throw new ScriptDispatchFatalException(
                NativeErrors.Describe("Script fixed-field publish failed", status));
        }
    }
}

#if !ACACIA_BROWSER
internal sealed unsafe class NativeScriptFixedBlobHost : IScriptFixedBlobHost
{
    private readonly nuint[] _pageBases = new nuint[ScriptPacketWire.FixedArenaMaxPages];

    private NativeScriptFixedBlobHost()
    {
    }

    internal static NativeScriptFixedBlobHost Instance { get; } = new();

    public bool IsLive(ScriptFixedBlob blob)
        => TryResolveLiveSlot(blob, out _, out _);

    public StatusCode Lookup(ScriptOwnerKey owner, out ScriptFixedBlob blob)
        => ScriptFixedBlobHostOperations.Lookup(owner, out blob);

    public bool TryRead(ScriptFixedBlob blob, int offset, Span<byte> destination)
    {
        if (offset < 0)
            throw new ArgumentOutOfRangeException(nameof(offset));
        if (!TryResolveLiveSlot(blob, out byte* payload, out int payloadLength))
            return false;
        if (offset > payloadLength || destination.Length > payloadLength - offset)
            return false;
        if (destination.IsEmpty)
            return true;
        new ReadOnlySpan<byte>(payload + offset, destination.Length).CopyTo(destination);
        uint* header = (uint*)(payload - ScriptPacketWire.FixedArenaSlotHeaderBytes);
        return Volatile.Read(ref header[0]) == blob.Generation;
    }

    public bool TryWrite(ScriptFixedBlob blob, int offset, ReadOnlySpan<byte> source)
    {
        if (offset < 0)
            throw new ArgumentOutOfRangeException(nameof(offset));
        if (!TryResolveLiveSlot(blob, out byte* payload, out int payloadLength))
            return false;
        if (offset > payloadLength || source.Length > payloadLength - offset)
            return false;
        if (source.IsEmpty)
            return true;
        source.CopyTo(new Span<byte>(payload + offset, source.Length));
        return true;
    }

    public void Publish(ReadOnlySpan<ulong> records)
        => ScriptFixedBlobHostOperations.Publish(records);

    private bool TryResolveLiveSlot(ScriptFixedBlob blob, out byte* payload, out int payloadLength)
    {
        payload = null;
        payloadLength = 0;
        if (blob.Generation == 0 ||
            blob.Page >= ScriptPacketWire.FixedArenaMaxPages ||
            blob.Length > ScriptPacketWire.MaxFixedBlobBytes)
        {
            return false;
        }
        int headerOffset = blob.WordOffset * ScriptPacketWire.FixedArenaWordBytes;
        int slotEnd = checked(headerOffset + ScriptPacketWire.FixedArenaSlotHeaderBytes + (int)blob.Length);
        if (slotEnd > ScriptPacketWire.FixedArenaPageBytes)
            return false;

        nuint pageBase = Volatile.Read(ref _pageBases[blob.Page]);
        if (pageBase == 0)
        {
            ulong rawBase = 0;
            StatusCode status = NativeMethods.acacia_script_fixed_arena_page_address(
                blob.Page,
                (IntPtr)(&rawBase));
            if (status != StatusCode.Ok || rawBase == 0)
                return false;
            pageBase = checked((nuint)rawBase);
            Volatile.Write(ref _pageBases[blob.Page], pageBase);
        }

        uint* header = (uint*)(pageBase + (nuint)headerOffset);
        uint liveGeneration = Volatile.Read(ref header[0]);
        uint liveLength = Volatile.Read(ref header[1]);
        if (liveGeneration != blob.Generation || liveLength != blob.Length)
            return false;

        payload = (byte*)header + ScriptPacketWire.FixedArenaSlotHeaderBytes;
        payloadLength = checked((int)liveLength);
        return true;
    }
}
#endif

#if ACACIA_BROWSER
internal sealed unsafe class BrowserScriptFixedBlobHost : IScriptFixedBlobHost
{
    private BrowserScriptFixedBlobHost()
    {
    }

    internal static BrowserScriptFixedBlobHost Instance { get; } = new();

    public bool IsLive(ScriptFixedBlob blob)
        => blob.Generation != 0 &&
            NativeMethods.acacia_web_fixed_arena_read(
                blob.Page,
                blob.WordOffset,
                blob.Generation,
                0,
                IntPtr.Zero,
                0) != 0;

    public StatusCode Lookup(ScriptOwnerKey owner, out ScriptFixedBlob blob)
        => ScriptFixedBlobHostOperations.Lookup(owner, out blob);

    public bool TryRead(ScriptFixedBlob blob, int offset, Span<byte> destination)
    {
        if (offset < 0)
            throw new ArgumentOutOfRangeException(nameof(offset));
        if (blob.Generation == 0 ||
            (ulong)(uint)offset + (ulong)(uint)destination.Length > blob.Length)
        {
            return false;
        }
        if (destination.IsEmpty)
            return IsLive(blob);
        fixed (byte* pointer = destination)
        {
            return NativeMethods.acacia_web_fixed_arena_read(
                blob.Page,
                blob.WordOffset,
                blob.Generation,
                (uint)offset,
                (IntPtr)pointer,
                (uint)destination.Length) != 0;
        }
    }

    public bool TryWrite(ScriptFixedBlob blob, int offset, ReadOnlySpan<byte> source)
    {
        if (offset < 0)
            throw new ArgumentOutOfRangeException(nameof(offset));
        if (blob.Generation == 0 ||
            (ulong)(uint)offset + (ulong)(uint)source.Length > blob.Length)
        {
            return false;
        }
        if (source.IsEmpty)
            return IsLive(blob);
        fixed (byte* pointer = source)
        {
            return NativeMethods.acacia_web_fixed_arena_write(
                blob.Page,
                blob.WordOffset,
                blob.Generation,
                (uint)offset,
                (IntPtr)pointer,
                (uint)source.Length) != 0;
        }
    }

    public void Publish(ReadOnlySpan<ulong> records)
        => ScriptFixedBlobHostOperations.Publish(records);
}
#endif

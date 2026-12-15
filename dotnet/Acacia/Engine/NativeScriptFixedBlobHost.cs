namespace Acacia.Engine;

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

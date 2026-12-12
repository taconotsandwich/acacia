using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptPacketWireTests
{
    [Fact]
    public void ScriptOwnerRoundTripsNonzeroAttachmentIdentityAtOffset32()
    {
        ScriptOwnerKey owner = ScriptOwnerKey.ForScript(1, 2, 3, 4);
        var bytes = new byte[ScriptPacketWire.OwnerKeySize];

        ScriptPacketWire.WriteOwnerKey(bytes, owner);

        Assert.Equal(owner, ScriptPacketWire.ReadOwnerKey(bytes));
        Assert.Equal(
            4UL,
            System.Buffers.Binary.BinaryPrimitives.ReadUInt64LittleEndian(bytes.AsSpan(32)));
        Assert.Throws<ArgumentOutOfRangeException>(() => ScriptOwnerKey.ForScript(1, 2, 3, 0));
        Assert.Throws<InvalidDataException>(() =>
            new ScriptOwnerKey(ScriptOwnerKind.Script, 1, 2, 3, 0, 0).Validate());
    }

    [Fact]
    public void AttachmentEntryRoundTripsEnabledStateAndRejectsNoncanonicalValues()
    {
        var entry = new ScriptDispatchAttachmentEntry(1, 2, 3, 4, 1);
        var bytes = new byte[ScriptPacketWire.DispatchAttachmentEntrySize];

        ScriptPacketWire.WriteDispatchAttachmentEntry(bytes, entry);

        Assert.Equal(entry, ScriptPacketWire.ReadDispatchAttachmentEntry(bytes));
        Assert.Equal(1, bytes[32]);
        for (int offset = 33; offset < bytes.Length; offset++)
            Assert.Equal(0, bytes[offset]);
        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.WriteDispatchAttachmentEntry(
                bytes,
                new ScriptDispatchAttachmentEntry(1, 2, 3, 0, 1)));
        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.WriteDispatchAttachmentEntry(
                bytes,
                new ScriptDispatchAttachmentEntry(1, 2, 3, 4, 2)));

        ScriptPacketWire.WriteDispatchAttachmentEntry(bytes, entry);
        bytes[33] = 1;
        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.ReadDispatchAttachmentEntry(bytes));

        var withBlob = new ScriptDispatchAttachmentEntry(
            1, 2, 3, 4, 1, new ScriptFixedBlob(2, 3, 16, 5));
        ScriptPacketWire.WriteDispatchAttachmentEntry(bytes, withBlob);
        Assert.Equal(withBlob, ScriptPacketWire.ReadDispatchAttachmentEntry(bytes));

        bytes[39] = 1;
        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.ReadDispatchAttachmentEntry(bytes));
    }

    [Fact]
    public void ErrorResponseRequiresOneCanonicalDetailBody()
    {
        ScriptPacketWire.ReadHeader(BuildErrorResponse(68, 64, 4));

        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.ReadHeader(BuildErrorResponse(64, 0, 0)));
        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.ReadHeader(BuildErrorResponse(72, 0, 0)));
        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.ReadHeader(BuildErrorResponse(76, 72, 4)));
        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.ReadHeader(BuildErrorResponse(72, 64, 4)));
    }

    [Fact]
    public void ErrorResponseRejectsTopLevelRecords()
    {
        byte[] packet = BuildErrorResponse(88, 0, 0, recordCount: 1, recordsOffset: 64);

        Assert.Throws<InvalidDataException>(() => ScriptPacketWire.ReadHeader(packet));
    }

    [Fact]
    public void HeaderOfAnotherAbiVersionIsRefused()
    {
        byte[] packet = BuildErrorResponse(68, 64, 4);
        const ushort unsupported = ScriptPacketWire.AbiVersion + 1;
        System.Buffers.Binary.BinaryPrimitives.WriteUInt16LittleEndian(packet.AsSpan(4, 2), unsupported);

        var error = Assert.Throws<InvalidDataException>(() => ScriptPacketWire.ReadHeader(packet));
        Assert.Equal(
            $"Script packet ABI: unsupported version {unsupported}; expected {ScriptPacketWire.AbiVersion}.",
            error.Message);
    }

    private static byte[] BuildErrorResponse(
        int usedBytes,
        int payloadOffset,
        int payloadLength,
        uint recordCount = 0,
        uint recordsOffset = 0)
    {
        var packet = new byte[usedBytes];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.Fetch,
                ScriptPacketFlags.Response,
                ScriptPacketStatus.LimitExceeded,
                checked((uint)usedBytes),
                checked((uint)usedBytes),
                recordCount,
                recordsOffset,
                checked((uint)payloadOffset),
                checked((uint)payloadLength),
                1,
                0,
                0));
        if (payloadLength != 0)
            packet.AsSpan(payloadOffset, payloadLength).Fill((byte)'x');
        return packet;
    }
}

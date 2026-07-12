using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptPacketWireTests
{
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

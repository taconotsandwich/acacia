using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests
{
    [Fact]
    public void WebSocketFramesMatchNativeCodec()
    {
        const ulong identity = 0x0102030405060708;
        byte[] message = ManagedNetWire.Encode(identity, ChannelKind.ReliableOrdered, "abc"u8);
        Assert.Equal(Convert.FromHexString("0000010203040506070800000003616263"), message);
        byte[] assignment = ManagedNetWire.EncodeClientIdentityAssignment(identity);
        Assert.Equal(Convert.FromHexString("8000000000000000000000000009010102030405060708"), assignment);
        Assert.True(ManagedNetWire.TryDecodeClientIdentityAssignment(assignment, out ulong assigned));
        Assert.Equal(identity, assigned);
        Assert.False(ManagedNetWire.TryDecode(assignment, out _, out _, out _));
    }
}

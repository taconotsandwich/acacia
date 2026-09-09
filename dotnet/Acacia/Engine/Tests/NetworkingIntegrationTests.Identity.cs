using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests
{
    [Theory]
    [InlineData(0x8000000000000000ul)]
    [InlineData(ulong.MaxValue)]
    public void ClientIdentity_PreservesHighBitThroughPublicationAndDisconnect(ulong identity)
    {
        var backend = new EcsIrFakeBackend { LocalIdentity = new ClientId(identity) };
        using var session = new NetSession(backend);
        ClientId observed = ClientId.None;
        session.ClientConnected += _ => observed = session.LocalClientId;
        session.StartClient(WebSocketClient(NetworkEndpoint.WebSocket("127.0.0.1", 7777)));
        Assert.Equal(ClientId.None, session.LocalClientId);
        backend.QueueConnected(1);
        session.Tick();
        Assert.Equal(identity, observed.Raw);
        Assert.Equal(identity, session.LocalClientId.Raw);
        backend.QueueDisconnected(1);
        session.Tick();
        Assert.Equal(ClientId.None, session.LocalClientId);
    }
}

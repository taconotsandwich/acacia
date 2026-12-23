using System.Collections.Concurrent;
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
        var backend = new ReplicationFakeBackend { LocalIdentity = new ConnectionId(identity) };
        using var session = new NetSession(backend);
        ConnectionId observed = ConnectionId.None;
        session.ClientConnected += _ => observed = session.LocalClientId;
        session.StartClient(WebSocketClient(NetworkEndpoint.WebSocket("127.0.0.1", 7777)));
        Assert.Equal(ConnectionId.None, session.LocalClientId);
        backend.QueueConnected(1);
        session.Tick();
        Assert.Equal(identity, observed.Raw);
        Assert.Equal(identity, session.LocalClientId.Raw);
        backend.QueueDisconnected(1);
        session.Tick();
        Assert.Equal(ConnectionId.None, session.LocalClientId);
    }

    [Fact]
    public async Task NetworkDisconnectClosesOneClientAndRaisesClientDisconnectedOnce()
    {
        int port = PickFreePort();
        using var server = new NativeNetworkHarness();
        using NetSession client = NetSession.Create();
        var disconnected = new ConcurrentQueue<ConnectionId>();
        server.StartServer(WebSocketServer((ushort)port));
        client.StartClient(WebSocketClient(NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port)));

        for (int i = 0; i < 200 && server.Connections.Count == 0; i++)
        {
            server.Tick();
            client.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }
        ConnectionId peer = Assert.Single(server.Connections);

        // A standalone world does not drive its replication bridge, so publish the authority role
        // and the connected peer the way the runtime world's native transport does.
        server.Invoke(session =>
        {
            session.ClientDisconnected += (id, _) => disconnected.Enqueue(id);
            Assert.Equal(0u, NativeReplicationBridge.Instance.SetSession(ReplicationBridgeRole.Server));
            Assert.Equal(0u, NativeReplicationBridge.Instance.PeerConnected(peer.Raw, 0));
            Network.Disconnect(peer);
            return true;
        });
        for (int i = 0; i < 200 && server.Connections.Count != 0; i++)
        {
            server.Tick();
            client.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }
        // Keep pumping so a duplicate disconnect event would surface.
        for (int i = 0; i < 10; i++)
        {
            server.Tick();
            client.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }

        Assert.Empty(server.Connections);
        Assert.Equal(peer, Assert.Single(disconnected));
        Assert.True(server.IsServer);
    }

    [Fact]
    public void NetworkDisconnectRejectsTheNoneClient() =>
        Assert.Throws<ArgumentException>(() => Network.Disconnect(ConnectionId.None));
}

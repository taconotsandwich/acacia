using System.Collections.Concurrent;
using System.Net;
using System.Net.Sockets;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests
{
    [Fact]
    public void NativeListenerPortSelection_RejectsPortsOccupiedByEitherProtocol()
    {
        using var tcp = new TcpListener(IPAddress.Loopback, 0);
        tcp.Start();
        ushort tcpPort = (ushort)((IPEndPoint)tcp.LocalEndpoint).Port;
        using var udp = new UdpClient(new IPEndPoint(IPAddress.Loopback, 0));
        ushort udpPort = (ushort)((IPEndPoint)udp.Client.LocalEndPoint!).Port;
        ushort[] occupied = [tcpPort, udpPort];
        Assert.Throws<InvalidOperationException>(() => PickFreePort(occupied));
        ushort available = PickFreePort([tcpPort, udpPort, .. Enumerable.Repeat((ushort)0, 32)]);
        Assert.DoesNotContain(available, occupied);
        using var udpCheck = new UdpClient(new IPEndPoint(IPAddress.Loopback, available));
        using var tcpCheck = new TcpListener(IPAddress.Loopback, available);
        tcpCheck.Start();
    }

    [Fact]
    public async Task NativeListeners_QuicAndWebSocketShareIdentityAndMessageRouting()
    {
        ushort port = (ushort)PickFreePort();
        using var identity = QuicLocalDevelopmentIdentity.Generate();
        using var server = new NativeNetworkHarness();
        using var nativeClient = new NativeNetworkHarness();
        using var browserClient = NetSession.Create();
        var authenticated = new ConcurrentQueue<bool>();
        var nativeReplies = new ConcurrentQueue<uint>();
        var browserReplies = new ConcurrentQueue<uint>();
        server.Invoke(session =>
        {
            session.ClientConnected += peer =>
                authenticated.Enqueue(
                    session.TryGetAuthenticatedIdentity(peer, out var principal) && principal is not null
                );
            return true;
        });
        server.OnMessage<Ping>(
            (peer, message) => server.Send(new Pong { Seq = message.Seq }, peer, ChannelKind.ReliableOrdered)
        );
        nativeClient.OnMessage<Pong>((_, message) => nativeReplies.Enqueue(message.Seq));
        browserClient.OnMessage<Pong>((_, message) => browserReplies.Enqueue(message.Seq));
        server.StartServer(
            new NetworkServerOptions(
                [
                    NetworkListener.Quic("127.0.0.1", port, identity.ServerIdentity),
                    NetworkListener.WebSocket("127.0.0.1", port, "/", WebSocketServerSecurity.LocalDevelopment()),
                ],
                NewAuthenticator()
            )
        );
        nativeClient.StartClient(
            NetworkClientOptions.Quic(NetworkEndpoint.Quic("127.0.0.1", port), identity.ClientTrust, NewCredentials())
        );
        browserClient.StartClient(WebSocketClient(NetworkEndpoint.WebSocket("127.0.0.1", port)));
        for (
            int i = 0;
            i < 400
                && (
                    server.Connections.Count != 2
                    || browserClient.Connections.Count != 1
                    || nativeClient.Connections.Count != 1
                );
            i++
        )
        {
            NetPump.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }
        Assert.Equal(2, server.Connections.Count);
        Assert.Equal(new[] { true, true }, authenticated.ToArray());
        Assert.NotEqual(nativeClient.LocalClientId, browserClient.LocalClientId);
        Assert.Contains(nativeClient.LocalClientId, server.Connections);
        Assert.Contains(browserClient.LocalClientId, server.Connections);
        nativeClient.Send(new Ping { Seq = 11 }, SendTarget.Server);
        browserClient.Send(new Ping { Seq = 22 }, SendTarget.Server);
        for (int i = 0; i < 400 && (nativeReplies.IsEmpty || browserReplies.IsEmpty); i++)
        {
            NetPump.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }
        Assert.Equal(new uint[] { 11 }, nativeReplies.ToArray());
        Assert.Equal(new uint[] { 22 }, browserReplies.ToArray());
        Assert.Equal(2ul, server.Invoke(session => session.Stats.ConnectionsOpened));
        server.Stop();
        using var tcp = new TcpListener(IPAddress.Loopback, port);
        tcp.Start();
        using var udp = new UdpClient(new IPEndPoint(IPAddress.Loopback, port));
        Assert.Empty(server.Connections);
    }

    [Fact]
    public void NativeListeners_FailedSecondBindRollsBackFirstAndAllowsRestart()
    {
        ushort first = (ushort)PickFreePort();
        using var occupied = new TcpListener(IPAddress.Loopback, 0);
        occupied.Start();
        ushort second = (ushort)((IPEndPoint)occupied.LocalEndpoint).Port;
        using var server = new NativeNetworkHarness();
        Assert.Throws<NetException>(() =>
            server.StartServer(
                new NetworkServerOptions(
                    [
                        NetworkListener.WebSocket("127.0.0.1", first, "/", WebSocketServerSecurity.LocalDevelopment()),
                        NetworkListener.WebSocket("127.0.0.1", second, "/", WebSocketServerSecurity.LocalDevelopment()),
                    ],
                    NewAuthenticator()
                )
            )
        );
        Assert.False(server.IsServer);
        using (var released = new TcpListener(IPAddress.Loopback, first))
            released.Start();
        server.StartServer(
            new NetworkServerOptions(
                [NetworkListener.WebSocket("127.0.0.1", first, "/", WebSocketServerSecurity.LocalDevelopment())],
                NewAuthenticator()
            )
        );
        Assert.True(server.IsServer);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void BoundEndpoints_NameEveryListenerInOrderWhileAServerRuns(bool asHost)
    {
        if (!NativeAvailable)
            return;

        ushort first = (ushort)PickFreePort();
        ushort second;
        using (var taken = new TcpListener(IPAddress.Loopback, first))
        {
            taken.Start();
            second = PickFreePort();
        }
        using var identity = QuicLocalDevelopmentIdentity.Generate();
        using var server = new NativeNetworkHarness();
        NetworkServerOptions options = new NetworkServerOptions(
            [
                NetworkListener.WebSocket("127.0.0.1", first, "/a,b\tc", WebSocketServerSecurity.LocalDevelopment()),
                NetworkListener.Quic("127.0.0.1", first, identity.ServerIdentity),
                NetworkListener.WebSocket(
                    "127.0.0.1",
                    second,
                    "/",
                    WebSocketServerSecurity.Tls(identity.ServerIdentity)
                ),
            ],
            NewAuthenticator()
        );
        Assert.Empty(server.Invoke(session => session.BoundEndpoints));

        server.Invoke(session =>
        {
            if (asHost)
                session.StartHost(options);
            else
                session.StartServer(options);
            return true;
        });

        NetworkEndpoint[] expected =
        [
            NetworkEndpoint.WebSocket("127.0.0.1", first, "/a,b\tc"),
            NetworkEndpoint.Quic("127.0.0.1", first),
            NetworkEndpoint.WebSocket("127.0.0.1", second, secure: true),
        ];
        Assert.Equal(expected, server.Invoke(session => session.BoundEndpoints));
        server.Stop();
        Assert.Empty(server.Invoke(session => session.BoundEndpoints));
    }

    [Fact]
    public void BoundEndpoints_OfTheDefaultSessionAreReadThroughNetwork()
    {
        if (!NativeAvailable)
            return;

        SessionManager.ResetDefault(null);
        Assert.Empty(Network.BoundEndpoints);
        Assert.False(SessionManager.TryGetExistingDefault(out _));

        ushort port = (ushort)PickFreePort();
        SessionManager.ResetDefault(NetSession.CreateStandalone());
        try
        {
            Network.StartServer(WebSocketServer(port, path: "/game"));

            Assert.Equal([NetworkEndpoint.WebSocket("127.0.0.1", port, "/game")], Network.BoundEndpoints);
            Network.Stop();
            Assert.Empty(Network.BoundEndpoints);
        }
        finally
        {
            SessionManager.ResetDefault(null);
        }
    }

    [Fact]
    public void BoundEndpoints_AreEmptyForAClientAndRefusedAfterDispose()
    {
        if (!NativeAvailable)
            return;

        ushort port = (ushort)PickFreePort();
        using var server = new NativeNetworkHarness();
        server.StartServer(WebSocketServer(port));
        NetSession client = NetSession.Create();
        client.StartClient(WebSocketClient(NetworkEndpoint.WebSocket("127.0.0.1", port)));

        Assert.Empty(client.BoundEndpoints);
        client.Dispose();
        Assert.Throws<ObjectDisposedException>(() => client.BoundEndpoints);
    }
}

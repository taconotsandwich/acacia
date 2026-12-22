using System.Net;
using System.Net.Sockets;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests
{
    [Fact]
    public void ServerOptions_ReplaceTheIdentityOfEveryQuicListener()
    {
        using NetworkServerIdentity first = NetworkServerIdentity.FromDer(
            [
                [1],
            ],
            [2]
        );
        using NetworkServerIdentity second = NetworkServerIdentity.FromDer(
            [
                [3],
            ],
            [4]
        );
        WebSocketServerSecurity security = WebSocketServerSecurity.Tls(first);
        var options = new NetworkServerOptions(
            NewAuthenticator(),
            [
                NetworkListener.Quic(1, first, "127.0.0.1"),
                NetworkListener.QuicWithOptionalIdentity(2, "::1", null),
                NetworkListener.WebSocket(3, "127.0.0.2", "/game", security, ["https://game.example"]),
            ],
            developmentCertificate: [1]
        );

        NetworkServerOptions replaced = options.WithQuicIdentity(second);

        Assert.Same(options.Authenticator, replaced.Authenticator);
        Assert.Null(replaced.DevelopmentCertificate);
        Assert.Equal(["127.0.0.1:1", "::1:2", "127.0.0.2:3"], replaced.Listeners.Select(l => $"{l.Host}:{l.Port}"));
        Assert.Same(second, replaced.Listeners[0].Identity);
        Assert.Same(second, replaced.Listeners[1].Identity);
        Assert.Same(options.Listeners[2], replaced.Listeners[2]);
        Assert.Same(first, options.Listeners[0].Identity);
        Assert.Null(options.Listeners[1].Identity);
        Assert.Equal([1], options.DevelopmentCertificate);
        Assert.Throws<ArgumentNullException>(() => options.WithQuicIdentity(null!));
    }

    [Fact]
    public void ServerOptions_ReplaceTheSecurityOfEveryWebSocketListener()
    {
        using NetworkServerIdentity identity = NetworkServerIdentity.FromDer(
            [
                [1],
            ],
            [2]
        );
        WebSocketServerSecurity first = WebSocketServerSecurity.Tls(identity);
        WebSocketServerSecurity second = WebSocketServerSecurity.BehindTlsProxy();
        var options = new NetworkServerOptions(
            NewAuthenticator(),
            [
                NetworkListener.WebSocket(1, "127.0.0.1", "/game", first, ["https://game.example"]),
                NetworkListener.Quic(2, identity),
                NetworkListener.WebSocket(3),
            ],
            developmentCertificate: [1]
        );

        NetworkServerOptions replaced = options.WithWebSocketSecurity(second);

        NetworkListener listener = replaced.Listeners[0];
        Assert.Same(options.Authenticator, replaced.Authenticator);
        Assert.Equal([1], replaced.DevelopmentCertificate);
        Assert.Equal(("127.0.0.1", (ushort)1, "/game"), (listener.Host, listener.Port, listener.Path));
        Assert.Equal(["https://game.example"], listener.AllowedOrigins);
        Assert.Same(second, listener.WebSocketSecurity);
        Assert.Same(options.Listeners[1], replaced.Listeners[1]);
        Assert.Same(second, replaced.Listeners[2].WebSocketSecurity);
        Assert.Same(first, options.Listeners[0].WebSocketSecurity);
        Assert.Throws<ArgumentNullException>(() => options.WithWebSocketSecurity(null!));
    }

    [Fact]
    public void ListenerPortZero_TakesAFreePortOnEveryStart()
    {
        if (!NativeAvailable)
            return;

        using var identity = QuicLocalDevelopmentIdentity.Generate();
        using var server = new NativeNetworkHarness();
        NetworkServerOptions options = NetworkServerOptions.Listen(
            NewAuthenticator(),
            NetworkListener.Quic(0, identity.ServerIdentity, "127.0.0.1"),
            NetworkListener.WebSocket(0)
        );

        server.StartServer(options);
        IReadOnlyList<NetworkEndpoint> first = server.Invoke(session => session.BoundEndpoints);
        server.Stop();
        // The next start cannot be given a port that is taken.
        using var udp = new UdpClient(new IPEndPoint(IPAddress.Loopback, first[0].Port));
        using var tcp = new TcpListener(IPAddress.Loopback, first[1].Port);
        tcp.Start();
        server.StartServer(options);
        IReadOnlyList<NetworkEndpoint> second = server.Invoke(session => session.BoundEndpoints);

        foreach (IReadOnlyList<NetworkEndpoint> bound in new[] { first, second })
        {
            Assert.Equal(
                [
                    NetworkEndpoint.Quic("127.0.0.1", bound[0].Port),
                    NetworkEndpoint.WebSocket("127.0.0.1", bound[1].Port),
                ],
                bound
            );
            Assert.DoesNotContain(bound, endpoint => endpoint.Port == 0);
        }
        Assert.NotEqual(first[0].Port, second[0].Port);
        Assert.NotEqual(first[1].Port, second[1].Port);
    }

    [Fact]
    public void QuicEndpointPortZero_IsForAListenerOnly()
    {
        Assert.Equal(new IPEndPoint(IPAddress.IPv6Loopback, 0), QuicEndpointResolver.ResolveOne("[::1]", 0));

        ArgumentException error = Assert.Throws<ArgumentException>(() =>
            QuicEndpointResolver.Resolve(NetworkEndpoint.Quic("127.0.0.1", 0))
        );
        Assert.Contains("port must be non-zero", error.Message);
    }

    [Fact]
    public void QuicListenerWithoutAnIdentity_RefusesTheStartAndNamesBothWaysToSetOne()
    {
        if (!NativeAvailable)
            return;

        using var identity = QuicLocalDevelopmentIdentity.Generate();
        using var server = new NativeNetworkHarness();
        var options = new NetworkServerOptions(
            NewAuthenticator(),
            [NetworkListener.WebSocket(0), NetworkListener.QuicWithOptionalIdentity(0, "127.0.0.1", null)]
        );

        NetException error = Assert.Throws<NetException>(() => server.StartServer(options));

        Assert.Equal(NetError.Transport, error.Error);
        Assert.Contains("`net.quic.identity`", error.Message);
        Assert.Contains("`NetworkServerOptions.WithQuicIdentity`", error.Message);
        Assert.False(server.IsServer);
        server.StartServer(options.WithQuicIdentity(identity.ServerIdentity));
        Assert.True(server.IsServer);
    }
}

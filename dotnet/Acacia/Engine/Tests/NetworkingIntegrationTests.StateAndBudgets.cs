// W4c end-to-end networking integration tests.
//
// Exercises the W4b FFI + W4c source-generator + W4c managed API pipeline
// end-to-end. The "full pipeline" tests (in-process ping/pong over real
// QUIC, two-process ping/pong, NetEvent surface) require the native
// `acacia_net` cdylib to be loadable from the test process. That cdylib
// is produced by the `acacia-net` crate's ffi feature and is *not*
// available to the bare `dotnet test` host today, so the network-touching
// tests are skipped when `acacia_net` cannot be resolved. The
// wire-compatibility and pure-managed state-machine tests run
// unconditionally because they never cross the FFI boundary.
//
// References:
//   crates/acacia-net/examples/smoke.rs            -- the Rust-side pattern
//   crates/acacia-net/src/ffi.rs                   -- the C ABI we bind
//   crates/acacia-net/src/core/message.rs          -- the locked Rust hash
//   dotnet/Acacia/Engine/Networking/AcaciaNet.cs         -- the public managed API
//   dotnet/Acacia/Engine/Networking/NetSession.cs        -- the session backing
//   dotnet/Acacia/Engine/Networking/AcaciaNetPostcard.cs -- the postcard codec

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Channels;
using System.Threading.Tasks;
using Acacia.Engine;
using Acacia.Engine.Networking;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests {

    [Fact]
    public void StateMachine_TransportKindRequiresExplicitValue()
    {
        Assert.Equal((byte)0, (byte)NetworkTransportKind.Unspecified);
        Assert.Throws<ArgumentException>(() =>
            new NetworkEndpoint(NetworkTransportKind.Unspecified, "127.0.0.1", 7777));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NetworkEndpoint((NetworkTransportKind)byte.MaxValue, "127.0.0.1", 7777));
        Assert.Equal(
            ["Unspecified", "Quic", "WebSocket"],
            Enum.GetNames<NetworkTransportKind>());
    }

    [Fact]
    public void StateMachine_WebSocketEndpointParsesUri()
    {
        NetworkEndpoint endpoint = NetworkEndpoint.WebSocket(new Uri("wss://example.test:9443/game"));

        Assert.Equal(NetworkTransportKind.WebSocket, endpoint.Transport);
        Assert.Equal("example.test", endpoint.Host);
        Assert.Equal((ushort)9443, endpoint.Port);
        Assert.Equal("/game", endpoint.Path);
        Assert.True(endpoint.Secure);
        Assert.Equal("wss://example.test:9443/game", endpoint.ToUri().ToString().TrimEnd('/'));
    }

    [Fact]
    public void StateMachine_QuicEndpointPreservesDnsHostAndFormatsIpv6()
    {
        NetworkEndpoint dns = NetworkEndpoint.Quic("edge.game.example", 7443);
        NetworkEndpoint parsedDns = NetworkEndpoint.Quic("edge.game.example:7443");
        NetworkEndpoint ipv6 = NetworkEndpoint.Quic("2001:db8::42", 7443);
        NetworkEndpoint parsedIpv6 = NetworkEndpoint.Quic("[2001:db8::42]:7443");

        Assert.Equal("edge.game.example", dns.Host);
        Assert.Equal((ushort)7443, dns.Port);
        Assert.Equal("edge.game.example:7443", dns.Address);
        Assert.True(dns.Secure);
        Assert.Equal(dns, parsedDns);
        Assert.Equal("[2001:db8::42]:7443", ipv6.Address);
        Assert.Equal("[2001:db8::42]:7443", parsedIpv6.Address);
    }

    [Fact]
    public void StateMachine_QuicResolverBoundsAndDeduplicatesIpCandidates()
    {
        var addresses = new List<IPAddress>
        {
            IPAddress.Parse("2001:db8::1"),
            IPAddress.Parse("2001:db8::1"),
        };
        for (int i = 1; i <= 12; i++)
            addresses.Add(IPAddress.Parse($"192.0.2.{i}"));

        IReadOnlyList<IPEndPoint> candidates =
            QuicEndpointResolver.SelectCandidates(7443, addresses);

        Assert.Equal(QuicEndpointResolver.MaxCandidates, candidates.Count);
        Assert.Equal("[2001:db8::1]:7443", candidates[0].ToString());
        Assert.Equal(candidates.Count, candidates.Select(candidate => candidate.Address).Distinct().Count());
    }

    [Fact]
    public void StateMachine_QuicTlsServerNameIsIndependentFromDialHost()
    {
        NetworkEndpoint endpoint = NetworkEndpoint.Quic("global-lb.example", 443);
        QuicClientTrust trust = QuicClientTrust.WebPki("game-origin.example");
        NetworkClientOptions options = NetworkClientOptions.Quic(endpoint, trust, NewCredentials());

        Assert.Equal("global-lb.example", options.Endpoint.Host);
        Assert.Equal("game-origin.example", options.QuicTrust!.ServerName);
    }

    [Fact]
    public void StateMachine_QuicServerIdentityDisposeGuardsAccessWhileSnapshotRemainsValid()
    {
        QuicServerIdentity identity = QuicServerIdentity.FromDer(
            new[] { new byte[] { 1, 2, 3 } },
            new byte[] { 9, 8, 7, 6 });
        QuicServerCredentialSnapshot snapshot = identity.CreateCredentialSnapshot();

        identity.Dispose();
        identity.Dispose();

        Assert.True(snapshot.PrivateKeyEquals(new byte[] { 9, 8, 7, 6 }));
        Assert.Equal(1, snapshot.CertificateCount);
        Assert.Throws<ObjectDisposedException>(() => identity.ExportPrivateKeyDer());
        Assert.Throws<ObjectDisposedException>(() => identity.ExportCertificateChainDer());
        Assert.Throws<ObjectDisposedException>(() => _ = identity.CertificateChainDer);

        snapshot.Dispose();
        Assert.Throws<ObjectDisposedException>(() => _ = snapshot.PrivateKeyLength);
    }

    [Fact]
    public async Task StateMachine_QuicCredentialSnapshotIsAtomicAgainstConcurrentDispose()
    {
        byte[] expectedKey = Enumerable.Range(1, 64).Select(value => (byte)value).ToArray();
        for (int iteration = 0; iteration < 32; iteration++)
        {
            using QuicServerIdentity identity = QuicServerIdentity.FromDer(
                new[] { new byte[] { 1, 2, 3 } },
                expectedKey);
            using var start = new ManualResetEventSlim(false);
            QuicServerCredentialSnapshot? snapshot = null;
            Exception? snapshotError = null;
            Task snapshotTask = Task.Run(() =>
            {
                start.Wait();
                try
                {
                    snapshot = identity.CreateCredentialSnapshot();
                }
                catch (Exception ex)
                {
                    snapshotError = ex;
                }
            });
            Task disposeTask = Task.Run(() =>
            {
                start.Wait();
                identity.Dispose();
            });

            start.Set();
            await Task.WhenAll(snapshotTask, disposeTask);

            if (snapshot != null)
            {
                Assert.True(snapshot.PrivateKeyEquals(expectedKey));
                snapshot.Dispose();
            }
            else
            {
                Assert.IsType<ObjectDisposedException>(snapshotError);
            }
        }
    }

    [Fact]
    public void QuicLocalDevelopmentIdentityDisposeForwardsToServerIdentity()
    {
        if (!NativeAvailable)
            return;

        QuicLocalDevelopmentIdentity development = QuicLocalDevelopmentIdentity.Generate();
        QuicServerIdentity serverIdentity = development.ServerIdentity;
        QuicServerCredentialSnapshot snapshot = serverIdentity.CreateCredentialSnapshot();

        development.Dispose();
        development.Dispose();

        Assert.True(snapshot.PrivateKeyLength > 0);
        Assert.Throws<ObjectDisposedException>(() => _ = development.ServerIdentity);
        Assert.Throws<ObjectDisposedException>(() => _ = development.ClientTrust);
        Assert.Throws<ObjectDisposedException>(() => serverIdentity.ExportPrivateKeyDer());
        snapshot.Dispose();
    }

    [Fact]
    public async Task ManagedWebSocketTransport_RoundTripsTypedMessages()
    {
        int port = PickFreePort();
        string path = "/acacia-net-test";
        using NetSession server = NetSession.Create();
        using NetSession client = NetSession.Create();
        var received = new List<uint>();
        ClientId serverObservedClient = ClientId.None;

        server.OnMessage<Ping>((from, ping) =>
        {
            serverObservedClient = from;
            var pong = new Pong { Seq = ping.Seq };
            server.Send(in pong, from, ChannelKind.ReliableOrdered);
        });
        client.OnMessage<Pong>((_, pong) => received.Add(pong.Seq));

        server.StartServer(WebSocketServer((ushort)port, "127.0.0.1", path));
        client.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port, path)));

        bool sent = false;
        for (int i = 0; i < 200 && received.Count == 0; i++)
        {
            server.Tick();
            client.Tick();
            if (!sent && client.Connections.Count > 0)
            {
                var ping = new Ping { Seq = 42 };
                client.Send(in ping, SendTarget.Server, ChannelKind.ReliableOrdered);
                sent = true;
            }
            await Task.Delay(10);
        }

        Assert.True(sent);
        Assert.True(serverObservedClient.IsValid);
        Assert.Contains(42u, received);
    }

    [Fact]
    public async Task ManagedWebSocketTransport_DrainsPayloadLargerThanInitialInboxBuffer()
    {
        int port = PickFreePort();
        string path = "/acacia-net-large-inbox-test";
        using NetSession server = NetSession.Create();
        using NetSession client = NetSession.Create();
        var received = new List<uint>();

        server.OnMessage<Ping>((_, ping) => received.Add(ping.Seq));
        server.StartServer(WebSocketServer((ushort)port, "127.0.0.1", path));
        client.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port, path)));

        bool sent = false;
        const uint Expected = 0xA11CE;
        byte[] payload = new byte[8_193];
        payload[0] = 0xCE;
        payload[1] = 0xA3;
        payload[2] = 0x28;
        for (int i = 0; i < 300 && received.Count == 0; i++)
        {
            server.Tick();
            client.Tick();
            if (!sent && client.Connections.Count > 0)
            {
                uint status = client.SendRaw(
                    Assert.Single(client.Connections),
                    PingTypeId,
                    ChannelKind.ReliableOrdered,
                    payload);
                Assert.Equal((uint)NetError.None, status);
                sent = true;
            }
            await Task.Delay(10);
        }

        Assert.True(sent);
        Assert.Equal(new uint[] { Expected }, received);
    }

    [Fact]
    public void ManagedWire_ApplicationPayloadBoundaryMatchesNativeFraming()
    {
        Assert.Equal(
            NetworkPayloadLimits.MaxTransportFrameBytes,
            NetworkPayloadLimits.MaxApplicationPayloadBytes
                + NetworkPayloadLimits.NativeCodecHeaderBytes);

        byte[] frame = ManagedNetWire.Encode(
            1,
            ChannelKind.ReliableOrdered,
            new byte[NetworkPayloadLimits.MaxApplicationPayloadBytes]);
        Assert.Equal(
            ManagedNetWire.HeaderSize + NetworkPayloadLimits.MaxApplicationPayloadBytes,
            frame.Length);

        NetException error = Assert.Throws<NetException>(() => ManagedNetWire.Encode(
            1,
            ChannelKind.ReliableOrdered,
            new byte[NetworkPayloadLimits.MaxApplicationPayloadBytes + 1]));
        Assert.Equal(NetError.FrameTooLarge, error.Error);
    }

    [Fact]
    public void ManagedWebSocketTransport_RejectsEveryNonOrderedChannel()
    {
        using var backend = new ManagedWebSocketNetBackend();
        foreach (ChannelKind channel in new[]
                 {
                     ChannelKind.ReliableUnordered,
                     ChannelKind.Unreliable,
                     (ChannelKind)byte.MaxValue,
                 })
        {
            NetException sendRegistration = Assert.Throws<NetException>(() =>
                backend.RegisterSend(11, channel));
            NetException receiveRegistration = Assert.Throws<NetException>(() =>
                backend.RegisterRecv(11, channel));
            NetException send = Assert.Throws<NetException>(() =>
                backend.SendBytes(new ClientId(1), 11, channel, new byte[] { 1 }));
            NetException encode = Assert.Throws<NetException>(() =>
                ManagedNetWire.Encode(11, channel, new byte[] { 1 }));

            Assert.Equal(NetError.Conflict, sendRegistration.Error);
            Assert.Equal(NetError.Conflict, receiveRegistration.Error);
            Assert.Equal(NetError.Conflict, send.Error);
            Assert.Equal(NetError.Conflict, encode.Error);
        }

        byte[] malformed = ManagedNetWire.Encode(
            11,
            ChannelKind.ReliableOrdered,
            new byte[] { 1 });
        malformed[5] = (byte)ChannelKind.ReliableUnordered;

        Assert.False(ManagedNetWire.TryDecode(
            malformed,
            out _,
            out _,
            out _));
    }

    [Fact]
    public async Task ManagedWebSocketTransport_ClosesPeerThatSendsInvalidChannelByte()
    {
        int port = PickFreePort();
        string path = "/acacia-net-invalid-channel";
        using NetSession server = NetSession.Create();
        using var socket = new ClientWebSocket();
        NetworkCredentials credentials = NewCredentials();
        byte[] credentialSnapshot = credentials.CreateSnapshot();
        try
        {
            server.StartServer(WebSocketServer((ushort)port, "127.0.0.1", path));
            await socket.ConnectAsync(
                NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port, path).ToUri(),
                CancellationToken.None);
            byte[] authentication = ManagedNetWire.EncodeAuthentication(credentialSnapshot);
            try
            {
                await socket.SendAsync(
                    authentication.AsMemory(),
                    WebSocketMessageType.Binary,
                    true,
                    CancellationToken.None);
            }
            finally
            {
                System.Security.Cryptography.CryptographicOperations.ZeroMemory(authentication);
            }

            byte[] identityFrame = new byte[ManagedNetWire.HeaderSize + sizeof(ulong)];
            WebSocketReceiveResult identityResult = await socket.ReceiveAsync(
                identityFrame,
                CancellationToken.None);
            Assert.Equal(WebSocketMessageType.Binary, identityResult.MessageType);
            Assert.True(identityResult.EndOfMessage);
            Assert.True(ManagedNetWire.TryDecodeClientIdentityAssignment(
                identityFrame.AsSpan(0, identityResult.Count),
                out _));

            byte[] invalidFrame = ManagedNetWire.Encode(
                31,
                ChannelKind.ReliableOrdered,
                new byte[] { 1 });
            invalidFrame[5] = byte.MaxValue;
            await socket.SendAsync(
                invalidFrame.AsMemory(),
                WebSocketMessageType.Binary,
                true,
                CancellationToken.None);

            byte[] closeBuffer = new byte[128];
            using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(2));
            WebSocketReceiveResult close = await socket.ReceiveAsync(closeBuffer, timeout.Token);

            Assert.Equal(WebSocketMessageType.Close, close.MessageType);
            Assert.Equal(WebSocketCloseStatus.PolicyViolation, close.CloseStatus);
        }
        finally
        {
            System.Security.Cryptography.CryptographicOperations.ZeroMemory(credentialSnapshot);
        }
    }

    [Fact]
    public void ManagedWebSocketTransport_DefaultFactoriesAllowOnlyLoopbackPlaintext()
    {
        NetworkServerOptions localServer = NetworkServerOptions.WebSocket(
            7777,
            NewAuthenticator());
        NetworkServerOptions remoteServer = NetworkServerOptions.WebSocket(
            7777,
            NewAuthenticator(),
            host: "game.example.test");
        NetworkClientOptions localClient = NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("localhost", 7777),
            NewCredentials());
        NetworkClientOptions remoteClient = NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("game.example.test", 7777),
            NewCredentials());
        NetworkClientOptions encryptedClient = NetworkClientOptions.WebSocket(
            NetworkEndpoint.WebSocket("game.example.test", 443, secure: true),
            NewCredentials());

        Assert.Equal(
            NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment,
            localServer.CredentialTransportPolicy);
        Assert.Equal(
            NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment,
            localClient.CredentialTransportPolicy);
        Assert.Equal(
            NetworkCredentialTransportPolicy.RequireEncryption,
            remoteServer.CredentialTransportPolicy);
        Assert.Equal(
            NetworkCredentialTransportPolicy.RequireEncryption,
            remoteClient.CredentialTransportPolicy);
        Assert.Equal(
            NetworkCredentialTransportPolicy.RequireEncryption,
            encryptedClient.CredentialTransportPolicy);
    }

    [Fact]
    public void ManagedWebSocketBudget_EnforcesGlobalCountBytesAndFragmentMemory()
    {
        var budget = new ManagedWebSocketBudget(
            maximumOutboundCount: 2,
            maximumOutboundBytes: 10,
            maximumFragmentedReceiveBytes: 8);

        Assert.True(budget.TryReserveOutbound(recipientCount: 2, frameBytes: 10));
        Assert.False(budget.TryReserveOutbound(recipientCount: 1, frameBytes: 1));
        Assert.Equal(2, budget.OutboundCount);
        Assert.Equal(10, budget.OutboundBytes);

        budget.ReleaseOutboundRecipient(frameBytes: 10, releaseFrame: false);
        Assert.Equal(1, budget.OutboundCount);
        Assert.Equal(10, budget.OutboundBytes);
        budget.ReleaseOutboundRecipient(frameBytes: 10, releaseFrame: true);
        Assert.Equal(0, budget.OutboundCount);
        Assert.Equal(0, budget.OutboundBytes);

        Assert.True(budget.TryReserveFragmentedReceive(8));
        Assert.False(budget.TryReserveFragmentedReceive(1));
        Assert.Equal(8, budget.FragmentedReceiveBytes);
        budget.ReleaseFragmentedReceive(8);
        Assert.Equal(0, budget.FragmentedReceiveBytes);
    }
}

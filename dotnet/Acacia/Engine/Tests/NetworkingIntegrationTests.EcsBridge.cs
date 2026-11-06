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

using System.Runtime.InteropServices;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests {

    [Fact]
    public void EcsIrBridge_AutomaticClientStopDiscardsRetainedInboundRecord()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge();
        using var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);
        NetworkClientOptions options = WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", 7777));

        session.StartClient(options);
        backend.QueueConnected(1);
        session.Tick();

        bridge.QueueInboundStatus(NetError.Backpressure);
        backend.QueueInbound(bridge.MessageTypeId, 1, [1]);
        session.Tick();
        Assert.Empty(bridge.Inbound);

        backend.QueueDisconnected(1);
        session.Tick();
        Assert.Equal(EcsIrBridgeRole.Offline, bridge.Transitions[^1].Role);

        session.StartClient(options);
        backend.QueueConnected(1);
        backend.QueueInbound(bridge.MessageTypeId, 1, [2]);
        session.Tick();

        (ulong peer, byte[] payload) = Assert.Single(bridge.Inbound);
        Assert.Equal(1UL, peer);
        Assert.Equal([2], payload);
    }

    [Fact]
    public void EcsIrBridge_DisposeRetriesDeactivationAfterDisconnectBackpressure()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge();
        var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);
        session.StartServer(WebSocketServer(7777));
        backend.QueueConnected(9);
        session.Tick();

        bridge.QueueInboundStatus(NetError.Backpressure);
        backend.QueueInbound(bridge.MessageTypeId, 9, [1]);
        session.Tick();
        backend.FailNextDisconnect = true;

        session.Dispose();

        Assert.Equal([9UL, 9UL], backend.DisconnectCalls);
        Assert.Equal(1, backend.StopCalls);
        Assert.Equal(EcsIrBridgeRole.Offline, bridge.Transitions[^1].Role);
        Assert.False(session.IsEcsIrBridgeActive);
    }

    [Fact]
    public void EcsIrBridge_DisposeAbandonsLocalRoleWhenWorldIsUnavailable()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge
        {
            OfflineTransitionStatus = (uint)NetError.WorldUnavailable,
        };
        var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);
        session.StartServer(WebSocketServer(7777));
        backend.QueueConnected(9);
        session.Tick();

        bridge.QueueInboundStatus(NetError.Backpressure);
        backend.QueueInbound(bridge.MessageTypeId, 9, [1]);
        session.Tick();

        session.Dispose();

        Assert.Equal(2, bridge.OfflineTransitionAttempts);
        Assert.False(session.IsEcsIrBridgeActive);
        Assert.Equal(EcsIrBridgeRole.Server, bridge.Transitions[^1].Role);
    }

    [Fact]
    public void EcsIrBridge_StopRetriesOnlyPendingWorldDeactivation()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge
        {
            OfflineTransitionStatus = (uint)NetError.WorldUnavailable,
        };
        using var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);
        session.StartServer(WebSocketServer(7777));

        NetException failure = Assert.Throws<NetException>(() => session.Stop());

        Assert.Equal(NetError.WorldUnavailable, failure.Error);
        Assert.True(session.IsStopping);
        Assert.Equal(1, backend.StopCalls);
        Assert.Throws<InvalidOperationException>(() =>
            session.StartServer(WebSocketServer(7778)));

        bridge.OfflineTransitionStatus = (uint)NetError.None;
        session.Stop();

        Assert.False(session.IsStopping);
        Assert.False(session.IsEcsIrBridgeActive);
        Assert.Equal(1, backend.StopCalls);
        Assert.Equal(EcsIrBridgeRole.Offline, bridge.Transitions[^1].Role);
    }

    [Fact]
    public void EcsIrBridge_StopContinuesAfterPeerClosedBeforeBridgeNotification()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge
        {
            FailNextPeerDisconnected = true,
        };
        using var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);
        session.StartServer(WebSocketServer(7777));
        backend.QueueConnected(9);
        session.Tick();

        NetException failure = Assert.Throws<NetException>(() => session.Stop());

        Assert.Equal(NetError.WorldUnavailable, failure.Error);
        Assert.True(session.IsStopping);
        Assert.Equal([9UL], backend.DisconnectCalls);
        Assert.Equal(0, backend.StopCalls);

        session.Stop();

        Assert.Equal([9UL, 9UL], backend.DisconnectCalls);
        Assert.Equal(1, backend.StopCalls);
        Assert.False(session.IsStopping);
        Assert.False(session.IsEcsIrBridgeActive);
    }

    [Fact]
    public void EcsIrBridge_StaleInboundPeerDoesNotDiscardFollowingRecord()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge();
        using var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);
        session.StartServer(WebSocketServer(7777));
        backend.QueueConnected(9);
        session.Tick();

        bridge.QueueInboundStatus(NetError.NotConnected);
        backend.QueueInbound(bridge.MessageTypeId, 8, [1]);
        backend.QueueInbound(bridge.MessageTypeId, 9, [2]);
        session.Tick();

        (ulong peer, byte[] payload) = Assert.Single(bridge.Inbound);
        Assert.Equal(9UL, peer);
        Assert.Equal([2], payload);
        Assert.Equal(0, backend.InboxLen(bridge.MessageTypeId));
    }

    [Fact]
    public void EcsIrBridge_ClientRoleTracksItsAuthenticatedUpstream()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge();
        using var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);

        session.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", 7777)));
        Assert.Equal(EcsIrBridgeRole.Client, Assert.Single(bridge.Transitions).Role);

        backend.QueueConnected(1);
        session.Tick();
        Assert.Equal([1UL], bridge.ConnectedPeers);
        Assert.Equal(session.LocalClientId.Raw, bridge.LocalClientIdentity);
        Assert.NotEqual(0UL, bridge.LocalClientIdentity);

        backend.QueueDisconnected(1);
        session.Tick();
        Assert.Equal(EcsIrBridgeRole.Offline, bridge.Transitions[^1].Role);
        Assert.Equal(0UL, bridge.LocalClientIdentity);
    }

    [Fact]
    public void EcsIrBridge_HostNeverRoutesPeerZeroBackIntoItsOwnWorld()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge();
        using var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);
        session.StartHost(WebSocketServer(7777));
        bridge.EnqueueOutbound(0, [1, 2, 3]);

        session.Tick();

        Assert.Empty(backend.Sent);
        Assert.Equal([(1UL, false)], bridge.Completions);
    }

    [Fact]
    public void EcsIrBridge_IndependentSessionsDoNotDriveTheRuntimeWorldBridge()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge();
        using var session = new NetSession(
            backend,
            allowsNativeQuic: false,
            ecsIrBridge: bridge);

        session.StartServer(WebSocketServer(7777));
        session.Tick();
        session.Stop();

        Assert.Empty(bridge.Transitions);
        Assert.Empty(backend.RegisteredSendTypes);
        Assert.Empty(backend.RegisteredReceiveTypes);
    }

    [Fact]
    public void EcsIrBridge_StandaloneSessionsDoNotOwnTheRuntimeWorldBridge()
    {
        Assert.True(NetSession.IsRuntimeWorldBridgeOwner(
            allowsNativeQuic: true,
            standaloneHandle: 0));
        Assert.False(NetSession.IsRuntimeWorldBridgeOwner(
            allowsNativeQuic: false,
            standaloneHandle: 0));
        Assert.False(NetSession.IsRuntimeWorldBridgeOwner(
            allowsNativeQuic: true,
            standaloneHandle: 1));
    }

    [Fact]
    public void EcsIrBridge_LeaseAbiLayoutIsLocked()
    {
        Assert.Equal(24, Marshal.SizeOf<FfiReplicationBridgeLease>());
        Assert.Equal(0, Marshal.OffsetOf<FfiReplicationBridgeLease>(
            nameof(FfiReplicationBridgeLease.LeaseId)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiReplicationBridgeLease>(
            nameof(FfiReplicationBridgeLease.Peer)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiReplicationBridgeLease>(
            nameof(FfiReplicationBridgeLease.PayloadLen)).ToInt32());
        Assert.Equal(20, Marshal.OffsetOf<FfiReplicationBridgeLease>(
            nameof(FfiReplicationBridgeLease.Reserved)).ToInt32());

        Assert.Equal(16, Marshal.SizeOf<FfiReplicationBridgeDisconnectLease>());
        Assert.Equal(0, Marshal.OffsetOf<FfiReplicationBridgeDisconnectLease>(
            nameof(FfiReplicationBridgeDisconnectLease.RequestId)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiReplicationBridgeDisconnectLease>(
            nameof(FfiReplicationBridgeDisconnectLease.Peer)).ToInt32());
    }

    [Fact]
    public void EcsIrBridge_GenerationSurvivesDefaultSessionReplacement()
    {
        ulong previousGeneration;
        var firstBridge = new FakeEcsIrBridge();
        using (var first = new NetSession(
            new EcsIrFakeBackend(),
            allowsNativeQuic: true,
            ecsIrBridge: firstBridge))
        {
            first.StartServer(WebSocketServer(7777));
            first.Stop();
            previousGeneration = firstBridge.Transitions[^1].Generation;
        }

        var replacementBridge = firstBridge;
        using var replacement = new NetSession(
            new EcsIrFakeBackend(),
            allowsNativeQuic: true,
            ecsIrBridge: replacementBridge);
        replacement.StartServer(WebSocketServer(7778));

        Assert.True(
            replacementBridge.Transitions[^1].Generation > previousGeneration);
    }

    [Fact]
    public void EcsIrBridge_DefersActivationUntilTheRuntimeWorldIsAvailable()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge { WorldAvailable = false };
        using var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);

        session.StartServer(WebSocketServer(7777));
        Assert.Empty(bridge.Transitions);
        Assert.Contains(
            (bridge.MessageTypeId, ChannelKind.ReliableOrdered),
            backend.RegisteredSendTypes);
        Assert.Contains(
            (bridge.MessageTypeId, ChannelKind.ReliableOrdered),
            backend.RegisteredReceiveTypes);

        backend.QueueConnected(12);
        backend.QueueInbound(bridge.MessageTypeId, 12, [1, 2, 3]);
        session.Tick();
        Assert.Empty(bridge.ConnectedPeers);
        Assert.Empty(bridge.Inbound);

        bridge.WorldAvailable = true;
        session.Tick();

        Assert.Equal(EcsIrBridgeRole.Server, Assert.Single(bridge.Transitions).Role);
        Assert.Contains(
            (bridge.MessageTypeId, ChannelKind.ReliableOrdered),
            backend.RegisteredSendTypes);
        Assert.Equal([12UL], bridge.ConnectedPeers);
        Assert.Collection(bridge.Inbound, inbound =>
        {
            Assert.Equal(12UL, inbound.Peer);
            Assert.Equal([1, 2, 3], inbound.Payload);
        });
    }

    [Theory]
    [InlineData((byte)1)]
    [InlineData((byte)2)]
    public void StateMachine_TerminalClientEventPreservesFailedStopForRetry(byte eventKind)
    {
        var backend = new StopFailsOnceBackend(eventKind);
        using var session = new NetSession(backend);
        var options = new NetworkClientOptions
        {
            Endpoint = NetworkEndpoint.WebSocket("127.0.0.1", 7777),
            Credentials = NewCredentials(),
            CredentialTransportPolicy =
                NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment,
        };

        session.StartClient(options);
        session.Tick();

        Assert.False(session.IsClient);
        Assert.False(session.IsServer);
        Assert.False(session.IsHost);
        Assert.True(session.IsStopping);
        Assert.Equal(1, backend.StopCalls);
        Assert.Throws<InvalidOperationException>(() => session.StartClient(options));

        session.Stop();

        Assert.False(session.IsStopping);
        Assert.Equal(2, backend.StopCalls);
        session.StartClient(options);
        Assert.True(session.IsClient);
    }

    [Fact]
    public async Task ManagedWebSocketConnectErrorResetsClientRoleAndCarriesDetail()
    {
        int unusedPort = PickFreePort();
        using NetSession session = NetSession.Create();
        bool sawError = false;
        session.ConnectionError += (_, error) => sawError = error == NetError.Transport;

        session.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)unusedPort)));

        for (int i = 0; i < 200 && !sawError; i++)
        {
            session.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }

        Assert.True(sawError);
        Assert.False(session.IsClient);
        Assert.False(session.IsServer);
        Assert.False(session.IsHost);
        Assert.NotEmpty(session.LastErrorDetail);
    }

    [Fact]
    public async Task ManagedWebSocketUpstreamDisconnectStopsOnlyTheClientRole()
    {
        int port = PickFreePort();
        using var server = new NativeNetworkHarness();
        using NetSession client = NetSession.Create();
        bool disconnected = false;
        client.ClientDisconnected += (_, _) => disconnected = true;

        server.StartServer(WebSocketServer((ushort)port));
        client.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port)));

        for (int i = 0; i < 200 && client.Connections.Count == 0; i++)
        {
            server.Tick();
            client.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }
        Assert.NotEmpty(client.Connections);

        server.Stop();
        for (int i = 0; i < 200 && !disconnected; i++)
        {
            client.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }

        Assert.True(disconnected);
        Assert.False(client.IsClient);
        Assert.False(client.IsServer);
        Assert.False(client.IsHost);
        Assert.Empty(client.Connections);
    }

    [Fact]
    public async Task ManagedWebSocketRemotePeerDisconnectKeepsServerRoleActive()
    {
        int port = PickFreePort();
        using var server = new NativeNetworkHarness();
        using NetSession client = NetSession.Create();
        server.StartServer(WebSocketServer((ushort)port));
        client.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port)));

        for (int i = 0; i < 200 && server.Connections.Count == 0; i++)
        {
            server.Tick();
            client.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }
        Assert.NotEmpty(server.Connections);

        client.Stop();
        for (int i = 0; i < 200 && server.Connections.Count != 0; i++)
        {
            server.Tick();
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }

        Assert.Empty(server.Connections);
        Assert.True(server.IsServer);
        Assert.False(server.IsClient);
        Assert.False(server.IsHost);
    }
}

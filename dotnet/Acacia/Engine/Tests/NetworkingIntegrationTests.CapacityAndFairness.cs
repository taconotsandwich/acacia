// End-to-end networking integration tests.
//
// Exercises the FFI, source-generator and managed API pipeline
// end-to-end. The "full pipeline" tests (in-process ping/pong over real
// QUIC, two-process ping/pong, NetEvent surface) require the native
// `acacia_net` cdylib to be loadable from the test process. That cdylib
// is produced by the `acacia-net-cdylib` crate and is *not*
// available to the bare `dotnet test` host today, so the network-touching
// tests are skipped when `acacia_net` cannot be resolved. The
// wire-compatibility and pure-managed state-machine tests run
// unconditionally because they never cross the FFI boundary.
//
// References:
//   crates/acacia-net/examples/smoke.rs            -- the Rust-side pattern
//   crates/acacia-net-ffi/src/lib.rs               -- the C ABI we bind
//   crates/acacia-net/src/core/message.rs          -- the locked Rust hash
//   dotnet/Acacia/Engine/Networking/AcaciaNet.cs         -- the public managed API
//   dotnet/Acacia/Engine/Networking/NetSession.cs        -- the session backing
//   dotnet/Acacia/Engine/Networking/AcaciaNetPostcard.cs -- the postcard codec

using System.Net;
using System.Net.Sockets;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests
{
    [Fact]
    public void ManagedHost_LocalDeliveryQueueIsBounded()
    {
        int port = PickFreePort();
        using NetSession host = NetSession.CreateStandalone();
        host.StartHost(WebSocketServer((ushort)port));

        for (int i = 0; i < NetSession.MaxLocalDeliveryCount; i++)
            host.Send(new Ping { Seq = (uint)i }, SendTarget.Server);

        NetException error = Assert.Throws<NetException>(() =>
            host.Send(new Ping { Seq = uint.MaxValue }, SendTarget.Server)
        );

        Assert.Equal(new NetError.Backpressure(), error.Error);
        Assert.Equal(NetSession.MaxLocalDeliveryCount, host.PendingLocalDeliveryCount);
    }

    [Fact]
    public void ManagedWebSocketBackend_EventAndInboxQueuesAreBoundedAndStopClearsThem()
    {
        using var backend = new ManagedWebSocketNetBackend();
        const ulong typeId = 0xA11CEUL;
        backend.RegisterRecv(typeId, ChannelKind.ReliableOrdered);

        for (int i = 0; i < ManagedWebSocketNetBackend.MaxInboxMessageCount; i++)
        {
            Assert.True(
                backend.TryEnqueueIncoming(
                    typeId,
                    new ConnectionId((ulong)(i + 1)),
                    ChannelKind.ReliableOrdered,
                    new byte[] { 1 }
                )
            );
        }
        Assert.False(
            backend.TryEnqueueIncoming(typeId, new ConnectionId(9999), ChannelKind.ReliableOrdered, new byte[] { 2 })
        );

        for (int i = 0; i < ManagedWebSocketNetBackend.MaxEventCount; i++)
        {
            Assert.True(
                backend.TryQueueEvent(
                    kind: 2,
                    conn: new ConnectionId((ulong)(i + 1)),
                    hasConn: true,
                    reason: new DisconnectReason.LocalClose()
                )
            );
        }
        Assert.False(
            backend.TryQueueEvent(
                kind: 2,
                conn: new ConnectionId(9999),
                hasConn: true,
                reason: new DisconnectReason.LocalClose()
            )
        );

        Assert.Equal(ManagedWebSocketNetBackend.MaxInboxMessageCount, backend.PendingInboxMessageCount);
        Assert.Equal(ManagedWebSocketNetBackend.MaxInboxMessageCount, backend.PendingInboxPayloadBytes);
        Assert.Equal(ManagedWebSocketNetBackend.MaxEventCount, backend.PendingEventCount);
        Assert.Equal(1UL, backend.DroppedEventCount);

        backend.Stop();

        Assert.Equal(0, backend.PendingInboxMessageCount);
        Assert.Equal(0, backend.PendingInboxPayloadBytes);
        Assert.Equal(0, backend.PendingEventCount);
        Assert.Equal(0, backend.InboxLen(typeId));
        Assert.Equal(0, backend.InboxNextPayloadLen(typeId));
        Assert.Equal(1UL, backend.DroppedEventCount);
    }

    [Fact]
    public void ManagedWebSocketBackend_InboxSaturationIsContainedPerPeer()
    {
        using var backend = new ManagedWebSocketNetBackend();
        const ulong typeId = 0xA11CEUL;
        var saturated = new ConnectionId(7);
        var healthy = new ConnectionId(8);
        backend.RegisterRecv(typeId, ChannelKind.ReliableOrdered);

        for (int i = 0; i < ManagedWebSocketNetBackend.MaxInboxMessageCountPerPeer; i++)
        {
            Assert.True(backend.TryEnqueueIncoming(typeId, saturated, ChannelKind.ReliableOrdered, new byte[] { 1 }));
        }

        Assert.False(backend.TryEnqueueIncoming(typeId, saturated, ChannelKind.ReliableOrdered, new byte[] { 2 }));
        Assert.True(backend.TryEnqueueIncoming(typeId, healthy, ChannelKind.ReliableOrdered, new byte[] { 3 }));
        Assert.Equal(ManagedWebSocketNetBackend.MaxInboxMessageCountPerPeer + 1, backend.PendingInboxMessageCount);
    }

    [Fact]
    public void ManagedWebSocketBackend_ErrorDetailIsUtf8Bounded()
    {
        using var backend = new ManagedWebSocketNetBackend();
        string detail = string.Concat(Enumerable.Repeat("network-failure-測試-", 40));

        Assert.True(
            backend.TryQueueEvent(
                kind: 2,
                conn: new ConnectionId(7),
                hasConn: true,
                reason: new DisconnectReason.Lost(detail)
            )
        );

        var events = new NetLifecycleEvent[1];
        Assert.Equal(1, backend.DrainEvents(events));
        NetLifecycleEvent netEvent = events[0];
        int byteCount = System.Text.Encoding.UTF8.GetByteCount(netEvent.Detail);
        Assert.InRange(byteCount, 1, ManagedWebSocketNetBackend.MaxEventDetailBytes);
        Assert.True(netEvent.DetailTruncated);
        Assert.StartsWith("network-failure-測試-", netEvent.Detail, StringComparison.Ordinal);
        Assert.DoesNotContain('\uFFFD', netEvent.Detail);
    }

    [Fact]
    public void GeneratedRpcRejectsUnknownMethodsBeforeCallingGameplay()
    {
        var script = new RpcRoutingFixture();
        byte[] arguments = new byte[40];
        System.Buffers.Binary.BinaryPrimitives.WriteUInt64LittleEndian(arguments.AsSpan(8), 1);
        System.Buffers.Binary.BinaryPrimitives.WriteUInt64LittleEndian(arguments.AsSpan(16), 1);
        Assert.Throws<InvalidOperationException>(() =>
            ((IGeneratedScriptMethods)script).InvokeScriptMethod(ulong.MaxValue, arguments)
        );
    }

    [Fact]
    public void StateMachine_StartFailureLeavesManagedRolesStopped()
    {
        if (!NativeAvailable)
            return;

        using var occupied = new TcpListener(IPAddress.Loopback, 0);
        occupied.Start();
        ushort port = (ushort)((IPEndPoint)occupied.LocalEndpoint).Port;
        using NetSession session = NetSession.CreateStandalone();

        Assert.Throws<NetException>(() => session.StartHost(WebSocketServer(port)));

        Assert.False(session.IsServer);
        Assert.False(session.IsClient);
        Assert.False(session.IsHost);
        Assert.Empty(session.Connections);
    }

    [Fact]
    public void StateMachine_ClientIdentityPublishesWithConnectedEvent()
    {
        var backend = new ReplicationFakeBackend();
        using var session = new NetSession(backend);

        session.StartClient(WebSocketClient(NetworkEndpoint.WebSocket("127.0.0.1", 7777)));

        Assert.Equal(ConnectionId.None, session.LocalClientId);
        Assert.Empty(session.Connections);

        backend.QueueConnected(1);
        session.Tick();

        Assert.Equal(new ConnectionId(99), session.LocalClientId);
        Assert.Equal([new ConnectionId(1)], session.Connections);
    }

    [Fact]
    public void StateMachine_IdentityLossBeforePumpRecoversTerminally()
    {
        var backend = new ReplicationFakeBackend { LocalIdentity = ConnectionId.None };
        using var session = new NetSession(backend);

        session.StartClient(WebSocketClient(NetworkEndpoint.WebSocket("127.0.0.1", 7777)));
        backend.QueueConnected(1);
        backend.QueueDisconnected(1);

        session.Tick();

        Assert.False(session.IsClient);
        Assert.False(session.IsServer);
        Assert.False(session.IsHost);
        Assert.False(session.IsStopping);
        Assert.Equal(ConnectionId.None, session.LocalClientId);
        Assert.Empty(session.Connections);
        Assert.Equal(1, backend.StopCalls);
    }

    [Fact]
    public void StateMachine_DroppedConnectedEventReconcilesClientIdentity()
    {
        var backend = new ReplicationFakeBackend();
        using var session = new NetSession(backend);

        session.StartClient(WebSocketClient(NetworkEndpoint.WebSocket("127.0.0.1", 7777)));
        backend.AddConnectionWithoutEvent(1);

        session.Tick();

        Assert.True(session.IsClient);
        Assert.Equal(new ConnectionId(99), session.LocalClientId);
        Assert.Equal([new ConnectionId(1)], session.Connections);
        Assert.Equal(0, backend.StopCalls);
    }

    [Fact]
    public void StateMachine_DroppedDisconnectEventClearsClientIdentity()
    {
        var backend = new ReplicationFakeBackend();
        using var session = new NetSession(backend);

        session.StartClient(WebSocketClient(NetworkEndpoint.WebSocket("127.0.0.1", 7777)));
        backend.QueueConnected(1);
        session.Tick();
        backend.RemoveConnectionWithoutEvent(1);

        session.Tick();

        Assert.False(session.IsClient);
        Assert.False(session.IsServer);
        Assert.False(session.IsHost);
        Assert.False(session.IsStopping);
        Assert.Equal(ConnectionId.None, session.LocalClientId);
        Assert.Empty(session.Connections);
        Assert.Equal(1, backend.StopCalls);
    }

    [Fact]
    public void ReplicationBridge_DefaultWorldSessionSynchronizesTransportLifecycleAndBatches()
    {
        var backend = new ReplicationFakeBackend();
        var bridge = new FakeReplicationBridge();
        using var session = new NetSession(backend, allowsNativeQuic: true, replicationBridge: bridge);

        session.StartServer(WebSocketServer(7777));

        (ReplicationBridgeRole role, ulong firstGeneration) = Assert.Single(bridge.Transitions);
        Assert.Equal(ReplicationBridgeRole.Server, role);
        Assert.NotEqual(0UL, firstGeneration);
        Assert.Contains((bridge.MessageTypeId, ChannelKind.ReliableOrdered), backend.RegisteredSendTypes);
        Assert.Contains((bridge.MessageTypeId, ChannelKind.ReliableOrdered), backend.RegisteredReceiveTypes);

        backend.QueueConnected(7);
        backend.QueueInbound(bridge.MessageTypeId, 7, [1, 2, 3]);
        bridge.EnqueueOutbound(7, [4, 5, 6]);
        session.Tick();

        Assert.Equal([7UL], bridge.ConnectedPeers);
        Assert.Collection(bridge.Inbound, inbound =>
        {
            Assert.Equal(7UL, inbound.Peer);
            Assert.Equal([1, 2, 3], inbound.Payload);
        });
        Assert.Collection(backend.Sent, sent =>
        {
            Assert.Equal(7UL, sent.Peer);
            Assert.Equal([4, 5, 6], sent.Payload);
        });
        Assert.Equal([(1UL, true)], bridge.Completions);

        bridge.RequestDisconnect(7);
        session.Tick();
        Assert.Equal([7UL], backend.DisconnectCalls);
        Assert.Equal([(1UL, true)], bridge.DisconnectCompletions);

        backend.QueueDisconnected(7);
        session.Tick();
        Assert.Equal([7UL], bridge.DisconnectedPeers);

        session.Stop();
        Assert.Equal(2, bridge.Transitions.Count);
        Assert.Equal(ReplicationBridgeRole.Offline, bridge.Transitions[1].Role);
        Assert.True(bridge.Transitions[1].Generation > firstGeneration);

        session.StartServer(WebSocketServer(7778));
        Assert.Equal(ReplicationBridgeRole.Server, bridge.Transitions[^1].Role);
        Assert.True(bridge.Transitions[^1].Generation > bridge.Transitions[^2].Generation);
    }

    [Fact]
    public void ReplicationBridge_BackpressureRetriesTheHeadBatchInOrder()
    {
        var backend = new ReplicationFakeBackend();
        var bridge = new FakeReplicationBridge();
        using var session = new NetSession(backend, allowsNativeQuic: true, replicationBridge: bridge);
        session.StartServer(WebSocketServer(7777));
        backend.QueueConnected(9);
        session.Tick();

        bridge.EnqueueOutbound(9, [1]);
        bridge.EnqueueOutbound(9, [2]);
        backend.FailNextSend = true;
        session.Tick();

        Assert.Collection(backend.Sent, sent =>
        {
            Assert.Equal(9UL, sent.Peer);
            Assert.Equal([1], sent.Payload);
        });
        Assert.Equal([(1UL, false)], bridge.Completions);

        session.Tick();

        Assert.Equal(3, backend.Sent.Count);
        Assert.All(backend.Sent, sent => Assert.Equal(9UL, sent.Peer));
        Assert.Equal([1], backend.Sent[0].Payload);
        Assert.Equal([1], backend.Sent[1].Payload);
        Assert.Equal([2], backend.Sent[2].Payload);
        Assert.Equal([(1UL, false), (2UL, true), (3UL, true)], bridge.Completions);
    }

    [Fact]
    public void ReplicationBridge_DisconnectBackpressureRetainsTheRequest()
    {
        var backend = new ReplicationFakeBackend();
        var bridge = new FakeReplicationBridge();
        using var session = new NetSession(backend, allowsNativeQuic: true, replicationBridge: bridge);
        session.StartServer(WebSocketServer(7777));
        backend.QueueConnected(9);
        session.Tick();

        bridge.RequestDisconnect(9);
        backend.FailNextDisconnect = true;
        session.Tick();

        Assert.Equal([9UL], backend.DisconnectCalls);
        Assert.Equal([(1UL, false)], bridge.DisconnectCompletions);

        session.Tick();

        Assert.Equal([9UL, 9UL], backend.DisconnectCalls);
        Assert.Equal([(1UL, false), (1UL, true)], bridge.DisconnectCompletions);
    }

    [Fact]
    public void ReplicationBridge_InboundBackpressureRetainsCurrentAndLaterRecords()
    {
        var backend = new ReplicationFakeBackend();
        var bridge = new FakeReplicationBridge();
        using var session = new NetSession(backend, allowsNativeQuic: true, replicationBridge: bridge);
        session.StartServer(WebSocketServer(7777));
        backend.QueueConnected(9);
        session.Tick();

        bridge.QueueInboundStatus(NetStatusCode.Backpressure);
        backend.QueueInbound(bridge.MessageTypeId, 9, [1]);
        backend.QueueInbound(bridge.MessageTypeId, 9, [2]);
        session.Tick();

        Assert.Empty(bridge.Inbound);
        Assert.Equal(1, backend.InboxLen(bridge.MessageTypeId));

        session.Tick();

        Assert.Collection(
            bridge.Inbound,
            inbound =>
            {
                Assert.Equal(9UL, inbound.Peer);
                Assert.Equal([1], inbound.Payload);
            },
            inbound =>
            {
                Assert.Equal(9UL, inbound.Peer);
                Assert.Equal([2], inbound.Payload);
            }
        );
        Assert.Equal(0, backend.InboxLen(bridge.MessageTypeId));
    }

    [Fact]
    public void ReplicationBridge_SaturatedInboundPeerDoesNotBlockHealthyPeer()
    {
        var backend = new ReplicationFakeBackend();
        var bridge = new FakeReplicationBridge();
        using var session = new NetSession(backend, allowsNativeQuic: true, replicationBridge: bridge);
        session.StartServer(WebSocketServer(7777));
        backend.QueueConnected(7);
        backend.QueueConnected(8);
        session.Tick();

        bridge.SaturateInboundPeer(7);
        backend.QueueInbound(bridge.MessageTypeId, 7, [1]);
        backend.QueueInbound(bridge.MessageTypeId, 8, [2]);
        session.Tick();

        (ulong peer, byte[] payload) = Assert.Single(bridge.Inbound);
        Assert.Equal(8UL, peer);
        Assert.Equal([2], payload);
        Assert.Equal([7UL], backend.DisconnectCalls);
        Assert.Single(bridge.DisconnectCompletions);
        Assert.True(bridge.DisconnectCompletions[0].Accepted);
    }
}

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
using System.Buffers.Binary;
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
    public void ManagedHost_LocalDeliveryQueueIsBounded()
    {
        int port = PickFreePort();
        using NetSession host = NetSession.Create();
        host.StartHost(WebSocketServer((ushort)port));

        for (int i = 0; i < NetSession.MaxLocalDeliveryCount; i++)
            host.Send(new Ping { Seq = (uint)i }, SendTarget.Server);

        NetException error = Assert.Throws<NetException>(() =>
            host.Send(new Ping { Seq = uint.MaxValue }, SendTarget.Server));

        Assert.Equal(NetError.Backpressure, error.Error);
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
            Assert.True(backend.TryEnqueueIncoming(
                typeId,
                new ClientId((ulong)(i + 1)),
                ChannelKind.ReliableOrdered,
                new byte[] { 1 }));
        }
        Assert.False(backend.TryEnqueueIncoming(
            typeId,
            new ClientId(9999),
            ChannelKind.ReliableOrdered,
            new byte[] { 2 }));

        for (int i = 0; i < ManagedWebSocketNetBackend.MaxEventCount; i++)
        {
            Assert.True(backend.TryQueueEvent(
                kind: 2,
                conn: new ClientId((ulong)(i + 1)),
                hasConn: true,
                reason: DisconnectReason.Error));
        }
        Assert.False(backend.TryQueueEvent(
            kind: 2,
            conn: new ClientId(9999),
            hasConn: true,
            reason: DisconnectReason.Error));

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
        var saturated = new ClientId(7);
        var healthy = new ClientId(8);
        backend.RegisterRecv(typeId, ChannelKind.ReliableOrdered);

        for (int i = 0;
            i < ManagedWebSocketNetBackend.MaxInboxMessageCountPerPeer;
            i++)
        {
            Assert.True(backend.TryEnqueueIncoming(
                typeId,
                saturated,
                ChannelKind.ReliableOrdered,
                new byte[] { 1 }));
        }

        Assert.False(backend.TryEnqueueIncoming(
            typeId,
            saturated,
            ChannelKind.ReliableOrdered,
            new byte[] { 2 }));
        Assert.True(backend.TryEnqueueIncoming(
            typeId,
            healthy,
            ChannelKind.ReliableOrdered,
            new byte[] { 3 }));
        Assert.Equal(
            ManagedWebSocketNetBackend.MaxInboxMessageCountPerPeer + 1,
            backend.PendingInboxMessageCount);
    }

    [Fact]
    public unsafe void ManagedWebSocketBackend_ErrorDetailIsUtf8Bounded()
    {
        using var backend = new ManagedWebSocketNetBackend();
        string detail = string.Concat(Enumerable.Repeat("network-failure-測試-", 40));

        Assert.True(backend.TryQueueEvent(
            kind: 2,
            conn: new ClientId(7),
            hasConn: true,
            reason: DisconnectReason.Error,
            detail: detail));

        Span<FfiNetEvent> events = stackalloc FfiNetEvent[1];
        Assert.Equal(1, backend.DrainEvents(events));
        FfiNetEvent netEvent = events[0];
        Assert.InRange(netEvent.DetailLen, (ushort)1, (ushort)240);
        Assert.Equal((byte)1, netEvent.DetailTruncated);
        byte* detailPtr = netEvent.Detail;
        string decoded = System.Text.Encoding.UTF8.GetString(detailPtr, netEvent.DetailLen);
        Assert.StartsWith("network-failure-測試-", decoded, StringComparison.Ordinal);
        Assert.DoesNotContain('\uFFFD', decoded);
    }

    [Fact]
    public void ManagedHost_GeneratedRpcRoutesQueueLocallyWithoutSelfConnection()
    {
        int port = PickFreePort();
        Network.StartHost(WebSocketServer((ushort)port));

        uint serverStatus = global::Acacia.Engine.Generated.NetworkRegistration
            .Rpc_Acacia_Engine_Tests_RpcRoutingFixture_ServerCommand(1);
        uint allStatus = global::Acacia.Engine.Generated.NetworkRegistration
            .Rpc_Acacia_Engine_Tests_RpcRoutingFixture_AllNotice(2);
        uint singleStatus = global::Acacia.Engine.Generated.NetworkRegistration
            .Rpc_Acacia_Engine_Tests_RpcRoutingFixture_SingleNotice(3);

        Assert.Equal((uint)NetError.None, serverStatus);
        Assert.Equal((uint)NetError.None, allStatus);
        Assert.Equal((uint)NetError.None, singleStatus);
        Assert.Empty(Network.Connections);
        Assert.Equal(3, SessionManager.Default.PendingLocalDeliveryCount);

        NetPump.Tick();

        Assert.Equal(0, SessionManager.Default.PendingLocalDeliveryCount);
    }

    [Fact]
    public void StateMachine_StartFailureLeavesManagedRolesStopped()
    {
        using NetSession session = NetSession.Create();

        Assert.Throws<ArgumentException>(() => session.StartHost(
            WebSocketServer(0)));

        Assert.False(session.IsServer);
        Assert.False(session.IsClient);
        Assert.False(session.IsHost);
        Assert.Empty(session.Connections);
    }

    [Fact]
    public void StateMachine_ClientIdentityPublishesWithConnectedEvent()
    {
        var backend = new EcsIrFakeBackend();
        using var session = new NetSession(backend);

        session.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", 7777)));

        Assert.Equal(ClientId.None, session.LocalClientId);
        Assert.Empty(session.Connections);

        backend.QueueConnected(1);
        session.Tick();

        Assert.Equal(new ClientId(99), session.LocalClientId);
        Assert.Equal([new ClientId(1)], session.Connections);
    }

    [Fact]
    public void StateMachine_IdentityLossBeforePumpRecoversTerminally()
    {
        var backend = new EcsIrFakeBackend
        {
            LocalIdentity = ClientId.None,
        };
        using var session = new NetSession(backend);

        session.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", 7777)));
        backend.QueueConnected(1);
        backend.QueueDisconnected(1);

        session.Tick();

        Assert.False(session.IsClient);
        Assert.False(session.IsServer);
        Assert.False(session.IsHost);
        Assert.False(session.IsStopping);
        Assert.Equal(ClientId.None, session.LocalClientId);
        Assert.Empty(session.Connections);
        Assert.Equal(1, backend.StopCalls);
    }

    [Fact]
    public void StateMachine_DroppedConnectedEventReconcilesClientIdentity()
    {
        var backend = new EcsIrFakeBackend();
        using var session = new NetSession(backend);

        session.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", 7777)));
        backend.AddConnectionWithoutEvent(1);

        session.Tick();

        Assert.True(session.IsClient);
        Assert.Equal(new ClientId(99), session.LocalClientId);
        Assert.Equal([new ClientId(1)], session.Connections);
        Assert.Equal(0, backend.StopCalls);
    }

    [Fact]
    public void StateMachine_DroppedDisconnectEventClearsClientIdentity()
    {
        var backend = new EcsIrFakeBackend();
        using var session = new NetSession(backend);

        session.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", 7777)));
        backend.QueueConnected(1);
        session.Tick();
        backend.RemoveConnectionWithoutEvent(1);

        session.Tick();

        Assert.False(session.IsClient);
        Assert.False(session.IsServer);
        Assert.False(session.IsHost);
        Assert.False(session.IsStopping);
        Assert.Equal(ClientId.None, session.LocalClientId);
        Assert.Empty(session.Connections);
        Assert.Equal(1, backend.StopCalls);
    }

    [Fact]
    public void EcsIrBridge_DefaultWorldSessionSynchronizesTransportLifecycleAndBatches()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge();
        using var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);

        session.StartServer(WebSocketServer(7777));

        (EcsIrBridgeRole role, ulong firstGeneration) = Assert.Single(bridge.Transitions);
        Assert.Equal(EcsIrBridgeRole.Server, role);
        Assert.NotEqual(0UL, firstGeneration);
        Assert.Contains(
            (bridge.MessageTypeId, ChannelKind.ReliableOrdered),
            backend.RegisteredSendTypes);
        Assert.Contains(
            (bridge.MessageTypeId, ChannelKind.ReliableOrdered),
            backend.RegisteredReceiveTypes);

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
        Assert.Equal(EcsIrBridgeRole.Offline, bridge.Transitions[1].Role);
        Assert.True(bridge.Transitions[1].Generation > firstGeneration);

        session.StartServer(WebSocketServer(7778));
        Assert.Equal(EcsIrBridgeRole.Server, bridge.Transitions[^1].Role);
        Assert.True(
            bridge.Transitions[^1].Generation > bridge.Transitions[^2].Generation);
    }

    [Fact]
    public void EcsIrBridge_BackpressureRetriesTheHeadBatchInOrder()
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
        Assert.Equal(
            [
                (1UL, false),
                (2UL, true),
                (3UL, true),
            ],
            bridge.Completions);
    }

    [Fact]
    public void EcsIrBridge_DisconnectBackpressureRetainsTheRequest()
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
    public void EcsIrBridge_InboundBackpressureRetainsCurrentAndLaterRecords()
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

        bridge.QueueInboundStatus(NetError.Backpressure);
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
            });
        Assert.Equal(0, backend.InboxLen(bridge.MessageTypeId));
    }

    [Fact]
    public void EcsIrBridge_SaturatedInboundPeerDoesNotBlockHealthyPeer()
    {
        var backend = new EcsIrFakeBackend();
        var bridge = new FakeEcsIrBridge();
        using var session = new NetSession(
            backend,
            allowsNativeQuic: true,
            ecsIrBridge: bridge);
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

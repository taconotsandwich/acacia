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
//   crates/acacia-net/FFI_CONTRACT.md              -- the C ABI we bind
//   crates/acacia-net/src/core/message.rs          -- the locked Rust hash
//   dotnet/Acacia/Engine/AcaciaNet.cs              -- the public managed API
//   dotnet/Acacia/Engine/NetSession.cs             -- the session backing
//   dotnet/Acacia/Engine/AcaciaNetBincode.cs       -- the bincode encoder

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
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests {

    [Fact]
    public async Task ManagedWebSocketBackend_SendPumpIsFifoAndKeepsCurrentSendCharged()
    {
        using var backend = new ManagedWebSocketNetBackend();
        using var socket = new ControlledSendWebSocket();
        var peer = new ClientId(41);
        backend.AttachPeerForTesting(peer, socket);

        backend.SendBytes(peer, 17, ChannelKind.ReliableOrdered, new byte[] { 1 });
        backend.SendBytes(peer, 17, ChannelKind.ReliableOrdered, new byte[] { 2 });
        backend.SendBytes(peer, 17, ChannelKind.ReliableOrdered, new byte[] { 3 });

        ControlledSend first = await socket.NextSendAsync().AsTask().WaitAsync(TimeSpan.FromSeconds(2));
        Assert.False(socket.TryReadSend(out _));
        Assert.Equal(3, backend.PendingOutboundSendCount);
        first.Complete();

        ControlledSend second = await socket.NextSendAsync().AsTask().WaitAsync(TimeSpan.FromSeconds(2));
        Assert.False(socket.TryReadSend(out _));
        Assert.Equal(2, backend.PendingOutboundSendCount);
        second.Complete();

        ControlledSend third = await socket.NextSendAsync().AsTask().WaitAsync(TimeSpan.FromSeconds(2));
        Assert.False(socket.TryReadSend(out _));
        Assert.Equal(1, backend.PendingOutboundSendCount);
        third.Complete();

        await WaitForAsync(() => backend.PendingOutboundSendCount == 0);
        Assert.Equal(new byte[] { 1 }, DecodeManagedPayload(first));
        Assert.Equal(new byte[] { 2 }, DecodeManagedPayload(second));
        Assert.Equal(new byte[] { 3 }, DecodeManagedPayload(third));
        Assert.Equal(0, backend.PendingOutboundFrameBytes);
    }

    [Fact]
    public async Task ManagedWebSocketBackend_BroadcastSharesFrameAndStopDrainsReservations()
    {
        using var backend = new ManagedWebSocketNetBackend();
        using var firstSocket = new ControlledSendWebSocket();
        using var secondSocket = new ControlledSendWebSocket();
        backend.AttachPeerForTesting(new ClientId(51), firstSocket);
        backend.AttachPeerForTesting(new ClientId(52), secondSocket);

        backend.BroadcastBytes(29, ChannelKind.ReliableOrdered, new byte[] { 7, 8, 9 });
        ControlledSend first = await firstSocket.NextSendAsync().AsTask().WaitAsync(TimeSpan.FromSeconds(2));
        ControlledSend second = await secondSocket.NextSendAsync().AsTask().WaitAsync(TimeSpan.FromSeconds(2));

        Assert.Same(first.Buffer, second.Buffer);
        Assert.Equal(2, backend.PendingOutboundSendCount);
        Assert.Equal(first.Count, backend.PendingOutboundFrameBytes);

        backend.Stop();

        Assert.Equal(0, backend.PendingOutboundSendCount);
        Assert.Equal(0, backend.PendingOutboundFrameBytes);
    }

    [Fact]
    public void ManagedWebSocketBackend_PlayExitRetiresCompletedBackgroundTaskEntries()
    {
        using var backend = new ManagedWebSocketNetBackend();
        backend.RetainCompletedBackgroundTaskForTesting(Task.CompletedTask);

        Assert.True(backend.WaitForPlayExitQuiescence());
        Assert.True(backend.IsQuiescedForPlayExit);
    }

#if ACACIA_BROWSER
    [Fact]
    public async Task Browser_ManagedWebSocketStopAbandonsHangingCloseWithoutWaiting()
    {
        using var backend = new ManagedWebSocketNetBackend();
        using var socket = new HangingCloseWebSocket();
        var peer = new ClientId(59);
        backend.AttachPeerForTesting(peer, socket);
        backend.Disconnect(peer);
        await socket.CloseEntered.WaitAsync(TimeSpan.FromSeconds(2));

        var elapsed = Stopwatch.StartNew();
        backend.Stop();
        elapsed.Stop();

        Assert.InRange(elapsed.ElapsedMilliseconds, 0, 200);
        Assert.True(socket.AbortCalled);
        Assert.True(backend.IsQuiescedForPlayExit);
        Assert.True(backend.WaitForPlayExitQuiescence());
        Assert.Empty(backend.ConnectionsSnapshot());
        Assert.Equal(0, backend.PendingOutboundSendCount);
        Assert.Equal(0, backend.PendingOutboundFrameBytes);

        Assert.True(SpinWait.SpinUntil(
            () => socket.CloseCancellationObserved,
            TimeSpan.FromSeconds(2)));
        var events = new FfiNetEvent[4];
        Assert.Equal(0, backend.DrainEvents(events));
    }
#endif

    [Fact]
    public async Task ManagedWebSocketBackend_GlobalByteBudgetAppliesAcrossPeers()
    {
        using var backend = new ManagedWebSocketNetBackend();
        using var firstSocket = new ControlledSendWebSocket();
        using var secondSocket = new ControlledSendWebSocket();
        var firstPeer = new ClientId(61);
        var secondPeer = new ClientId(62);
        backend.AttachPeerForTesting(firstPeer, firstSocket);
        backend.AttachPeerForTesting(secondPeer, secondSocket);

        backend.SendBytes(
            firstPeer,
            37,
            ChannelKind.ReliableOrdered,
            new byte[NetworkPayloadLimits.MaxApplicationPayloadBytes]);
        _ = await firstSocket.NextSendAsync().AsTask().WaitAsync(TimeSpan.FromSeconds(2));

        NetException backpressure = Assert.Throws<NetException>(() =>
            backend.SendBytes(
                secondPeer,
                37,
                ChannelKind.ReliableOrdered,
                ReadOnlySpan<byte>.Empty));

        Assert.Equal(NetError.Backpressure, backpressure.Error);
        Assert.Equal(1, backend.PendingOutboundSendCount);
        Assert.Equal(
            ManagedWebSocketNetBackend.MaxGlobalPendingSendBytes,
            backend.PendingOutboundFrameBytes);

        backend.Stop();
        Assert.Equal(0, backend.PendingOutboundSendCount);
        Assert.Equal(0, backend.PendingOutboundFrameBytes);
    }

    [Fact]
    public async Task ManagedWebSocketBackend_RejectionCloseIsBoundedAndAbortsSocket()
    {
        using var socket = new HangingCloseWebSocket();
        var elapsed = Stopwatch.StartNew();

        await ManagedWebSocketNetBackend.RejectSocketAsync(
            socket,
            WebSocketCloseStatus.PolicyViolation,
            "rejected").WaitAsync(TimeSpan.FromSeconds(2));

        elapsed.Stop();
        Assert.True(socket.CloseCancellationObserved);
        Assert.True(socket.AbortCalled);
        Assert.InRange(
            elapsed.ElapsedMilliseconds,
            ManagedWebSocketNetBackend.CloseHandshakeTimeoutMilliseconds / 2,
            1500);
    }

    [Fact]
    public async Task ManagedWebSocketBackend_DisconnectOfHangingPeerIsBoundedAndIdempotent()
    {
        using var backend = new ManagedWebSocketNetBackend();
        using var socket = new HangingCloseWebSocket();
        var peer = new ClientId(71);
        backend.AttachPeerForTesting(peer, socket);
        var elapsed = Stopwatch.StartNew();

        await Task.WhenAll(Enumerable.Range(0, 8).Select(_ => Task.Run(() => backend.Disconnect(peer))));
        await socket.CloseEntered.WaitAsync(TimeSpan.FromSeconds(2));
        await WaitForAsync(() => backend.ConnectionsSnapshot().Count == 0);

        elapsed.Stop();
        Assert.Equal(1, socket.CloseOutputCallCount);
        Assert.True(socket.CloseCancellationObserved);
        Assert.True(socket.AbortCalled);
        Assert.InRange(
            elapsed.ElapsedMilliseconds,
            ManagedWebSocketNetBackend.CloseHandshakeTimeoutMilliseconds / 2,
            1500);
        var events = new FfiNetEvent[4];
        Assert.Equal(1, backend.DrainEvents(events));
        Assert.Equal((byte)1, events[0].Kind);
        Assert.Equal((byte)0, events[0].DisconnectReason);
        Assert.Equal(0, backend.DrainEvents(events));
    }

    [Fact]
    public async Task ManagedWebSocketBackend_DisconnectCancelsSendsWithoutErrorEvent()
    {
        using var backend = new ManagedWebSocketNetBackend();
        using var socket = new ControlledSendWebSocket();
        var peer = new ClientId(72);
        backend.AttachPeerForTesting(peer, socket);
        backend.SendBytes(peer, 37, ChannelKind.ReliableOrdered, new byte[] { 1 });
        _ = await socket.NextSendAsync().AsTask().WaitAsync(TimeSpan.FromSeconds(2));

        backend.Disconnect(peer);
        await WaitForAsync(() => backend.ConnectionsSnapshot().Count == 0);
        await WaitForAsync(() => backend.PendingOutboundSendCount == 0);

        Assert.Equal(0, backend.PendingOutboundFrameBytes);
        Assert.Equal(WebSocketState.Aborted, socket.State);
        var events = new FfiNetEvent[4];
        Assert.Equal(1, backend.DrainEvents(events));
        Assert.Equal((byte)1, events[0].Kind);
        Assert.Equal((byte)0, events[0].DisconnectReason);
    }

    [Fact]
    public async Task ManagedWebSocketBackend_SendFailureAbortsSocketAndOrdersTerminalEvents()
    {
        using var backend = new ManagedWebSocketNetBackend();
        using var socket = new FailingSendWebSocket();
        var peer = new ClientId(75);
        backend.AttachPeerForTesting(peer, socket);
        Task<WebSocketReceiveResult> receive = socket.ReceiveAsync(
            new ArraySegment<byte>(new byte[1]),
            CancellationToken.None);

        backend.SendBytes(peer, 43, ChannelKind.ReliableOrdered, new byte[] { 1 });

        await socket.Aborted.WaitAsync(TimeSpan.FromSeconds(2));
        await Assert.ThrowsAsync<WebSocketException>(async () =>
        {
            _ = await receive.WaitAsync(TimeSpan.FromSeconds(2));
        });
        await WaitForAsync(() => backend.ConnectionsSnapshot().Count == 0);
        await WaitForAsync(() => backend.PendingOutboundSendCount == 0);

        Assert.Equal(WebSocketState.Aborted, socket.State);
        Assert.Equal(0, backend.PendingOutboundFrameBytes);
        var events = new FfiNetEvent[4];
        Assert.Equal(2, backend.DrainEvents(events));
        Assert.Equal((byte)2, events[0].Kind);
        Assert.Equal((byte)1, events[1].Kind);
        Assert.Equal((byte)2, events[1].DisconnectReason);
        Assert.Equal(0, backend.DrainEvents(events));
    }

    [Fact]
    public async Task ManagedWebSocketBackend_DisconnectingPeerDoesNotBlockBroadcast()
    {
        using var backend = new ManagedWebSocketNetBackend();
        using var closingSocket = new HangingCloseWebSocket();
        using var healthySocket = new ControlledSendWebSocket();
        var closingPeer = new ClientId(73);
        var healthyPeer = new ClientId(74);
        backend.AttachPeerForTesting(closingPeer, closingSocket);
        backend.AttachPeerForTesting(healthyPeer, healthySocket);

        backend.Disconnect(closingPeer);
        await closingSocket.CloseEntered.WaitAsync(TimeSpan.FromSeconds(2));
        NetException disconnected = Assert.Throws<NetException>(() =>
            backend.SendBytes(
                closingPeer,
                41,
                ChannelKind.ReliableOrdered,
                new byte[] { 1 }));
        Assert.Equal(NetError.NotConnected, disconnected.Error);

        backend.BroadcastBytes(41, ChannelKind.ReliableOrdered, new byte[] { 9 });
        ControlledSend healthy = await healthySocket.NextSendAsync()
            .AsTask()
            .WaitAsync(TimeSpan.FromSeconds(2));
        healthy.Complete();
        await WaitForAsync(() => backend.PendingOutboundSendCount == 0);

        Assert.Equal(new byte[] { 9 }, DecodeManagedPayload(healthy));
        Assert.Equal(0, closingSocket.SendCallCount);
        await WaitForAsync(() => backend.ConnectionsSnapshot().Count == 1);
        Assert.Contains(healthyPeer, backend.ConnectionsSnapshot());
    }

    [Fact]
    public async Task ManagedWebSocketTransport_AssignsAuthoritativeIdentityToSecondClient()
    {
        int port = PickFreePort();
        string path = "/acacia-net-identity-test";
        using NetSession server = NetSession.Create();
        using NetSession first = NetSession.Create();

        server.StartServer(WebSocketServer((ushort)port, "127.0.0.1", path));
        first.StartClient(WebSocketClient(
            NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port, path)));

        for (int i = 0; i < 300; i++)
        {
            server.Tick();
            first.Tick();
            if (first.LocalClientId.IsValid && server.Connections.Count == 1)
                break;
            await Task.Delay(10);
        }

        ClientId firstAuthoritative = first.LocalClientId;
        Assert.True(firstAuthoritative.IsValid);

        try
        {
            Network.StartClient(WebSocketClient(
                NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port, path)));

            for (int i = 0; i < 300; i++)
            {
                server.Tick();
                first.Tick();
                NetPump.Tick();
                if (Network.LocalClientId.IsValid && server.Connections.Count == 2)
                    break;
                await Task.Delay(10);
            }

            ClientId secondAuthoritative = Network.LocalClientId;
            ClientId firstLocalLink = Assert.Single(first.Connections);
            ClientId secondLocalLink = Assert.Single(Network.Connections);

            Assert.True(secondAuthoritative.IsValid);
            Assert.NotEqual(firstAuthoritative, secondAuthoritative);
            Assert.Equal(firstLocalLink, secondLocalLink);
            Assert.NotEqual(secondLocalLink, secondAuthoritative);
            Assert.Contains(firstAuthoritative, server.Connections);
            Assert.Contains(secondAuthoritative, server.Connections);

            var owned = new NetworkIdentity { Owner = secondAuthoritative };
            var ownedByFirstClient = new NetworkIdentity { Owner = firstAuthoritative };
            Assert.True(owned.IsOwner);
            Assert.False(ownedByFirstClient.IsOwner);
        }
        finally
        {
            SessionManager.ResetDefault(null);
        }
    }

    [Fact]
    public async Task ManagedWebSocketTransport_RestartRejectsStaleGenerationWork()
    {
        int port = PickFreePort();
        string path = "/acacia-net-restart-test";
        using NetSession server = NetSession.Create();
        using NetSession client = NetSession.Create();
        NetworkEndpoint endpoint = NetworkEndpoint.WebSocket("127.0.0.1", (ushort)port, path);
        NetworkClientOptions options = WebSocketClient(endpoint);
        server.StartServer(WebSocketServer((ushort)port, "127.0.0.1", path));
        client.StartClient(WebSocketClient(endpoint));

        for (int i = 0; i < 300; i++)
        {
            server.Tick();
            client.Tick();
            if (client.LocalClientId.IsValid && server.Connections.Count == 1)
                break;
            await Task.Delay(10);
        }
        ClientId firstIdentity = client.LocalClientId;
        Assert.True(firstIdentity.IsValid);

        client.Stop();
        for (int i = 0; i < 100 && server.Connections.Count != 0; i++)
        {
            server.Tick();
            await Task.Delay(10);
        }

        client.StartClient(options);
        for (int i = 0; i < 300; i++)
        {
            server.Tick();
            client.Tick();
            if (client.LocalClientId.IsValid && server.Connections.Count == 1)
                break;
            await Task.Delay(10);
        }
        ClientId restartedIdentity = client.LocalClientId;
        Assert.True(restartedIdentity.IsValid);
        Assert.NotEqual(firstIdentity, restartedIdentity);

        for (int i = 0; i < 30; i++)
        {
            server.Tick();
            client.Tick();
            await Task.Delay(10);
        }

        Assert.True(client.LocalClientId.IsValid);
        Assert.Single(client.Connections);
        Assert.Single(server.Connections);
        Assert.False(client.IsStopping);
    }

    [Fact]
    public void ManagedHost_QueuesTypedAndRawLocalDeliveryUntilTick()
    {
        int port = PickFreePort();
        using NetSession host = NetSession.Create();
        var received = new List<uint>();
        using IDisposable subscription = host.OnMessage<Ping>((from, ping) =>
        {
            Assert.Equal(ClientId.None, from);
            received.Add(ping.Seq);
        });

        host.StartHost(WebSocketServer((ushort)port));
        host.Send(new Ping { Seq = 10 }, SendTarget.Server, ChannelKind.ReliableOrdered);
        host.Broadcast(new Ping { Seq = 20 }, ChannelKind.ReliableOrdered);
        byte[] encoded = new byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(encoded, 30);
        uint rawStatus = host.SendRaw(
            ClientId.None,
            PingTypeId,
            ChannelKind.ReliableOrdered,
            encoded);

        Assert.Equal((uint)NetError.None, rawStatus);
        Assert.Empty(received);
        Assert.Empty(host.Connections);
        Assert.Equal(3, host.PendingLocalDeliveryCount);

        host.Tick();

        Assert.Equal(new uint[] { 10, 20, 30 }, received);
        Assert.Equal(0, host.PendingLocalDeliveryCount);
    }

    [Fact]
    public void ManagedHost_LocalDeliveryQueuedDuringHandlerWaitsForNextTick()
    {
        int port = PickFreePort();
        using NetSession host = NetSession.Create();
        var received = new List<uint>();
        using IDisposable subscription = host.OnMessage<Ping>((_, ping) =>
        {
            received.Add(ping.Seq);
            if (ping.Seq == 1)
                host.Send(new Ping { Seq = 2 }, SendTarget.Server);
        });
        host.StartHost(WebSocketServer((ushort)port));

        host.Send(new Ping { Seq = 1 }, SendTarget.Server);
        host.Tick();

        Assert.Equal(new uint[] { 1 }, received);
        Assert.Equal(1, host.PendingLocalDeliveryCount);

        host.Tick();

        Assert.Equal(new uint[] { 1, 2 }, received);
    }
}

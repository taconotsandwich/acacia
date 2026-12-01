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

using System.Net;
using System.Net.Sockets;
using Acacia.Engine.Networking;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests {

    private sealed class StopFailsOnceBackend : INetBackend, IManagedNetEventSource
    {
        private readonly byte _eventKind;
        private bool _eventPending = true;

        internal StopFailsOnceBackend(byte eventKind)
        {
            _eventKind = eventKind;
        }

        internal int StopCalls { get; private set; }

        public NetworkTransportKind Kind => NetworkTransportKind.WebSocket;
        public ClientId LocalClientId => ClientId.None;
        public ulong DroppedEventCount => 0;

        public void Tick() { }
        public void Listen(NetworkServerOptions options) { }
        public ClientId Connect(NetworkClientOptions options) => new(1);
        public void Disconnect(ClientId conn) { }
        public IReadOnlyCollection<ClientId> ConnectionsSnapshot() => Array.Empty<ClientId>();
        public bool TryGetAuthenticatedIdentity(
            ClientId client,
            out JoinTicketIdentity? identity)
        {
            identity = null;
            return false;
        }

        public void Stop()
        {
            StopCalls++;
            if (StopCalls == 1)
                throw new NetException("injected stop failure", NetError.Transport);
        }

        public void RegisterSend(ulong typeId, ChannelKind channel) { }
        public void RegisterRecv(ulong typeId, ChannelKind channel) { }
        public void SendBytes(
            ClientId target,
            ulong typeId,
            ChannelKind channel,
            ReadOnlySpan<byte> payload)
        { }
        public void BroadcastBytes(
            ulong typeId,
            ChannelKind channel,
            ReadOnlySpan<byte> payload)
        { }
        public uint RpcSend(
            ulong typeId,
            byte targetKind,
            ulong targetConn,
            ReadOnlySpan<byte> payload) => 0;

        public int DrainEvents(Span<NetLifecycleEvent> destination)
        {
            if (!_eventPending || destination.IsEmpty)
                return 0;
            destination[0] = new NetLifecycleEvent(
                (NetLifecycleEventKind)_eventKind,
                new ClientId(1),
                HasConnection: true,
                DisconnectReason: 1);
            _eventPending = false;
            return 1;
        }

        public int InboxLen(ulong typeId) => 0;
        public int InboxNextPayloadLen(ulong typeId) => 0;
        public int DrainInbox(
            ulong typeId,
            FfiRawIncoming[] records,
            int recordCapacity,
            byte[] payloadBuffer,
            int payloadCapacity,
            out int payloadUsed)
        {
            payloadUsed = 0;
            return 0;
        }

        public void Dispose() { }
    }

    private sealed class FakeEcsIrBridge : IEcsIrBridge
    {
        private readonly LinkedList<(ulong Peer, byte[] Payload)> _outbound = new();
        private readonly LinkedList<(ulong RequestId, ulong Peer)> _disconnectRequests = new();
        private readonly Queue<uint> _inboundStatuses = new();
        private readonly HashSet<ulong> _saturatedInboundPeers = new();
        private (ulong LeaseId, ulong Peer, byte[] Payload)? _activeLease;
        private (ulong RequestId, ulong Peer)? _activeDisconnectLease;
        private ulong _nextLeaseId = 1;
        private ulong _nextDisconnectRequestId = 1;

        public bool IsWorldAvailable => WorldAvailable;
        public ulong MessageTypeId => 0xC0DEC0DEC0DEC0DE;
        internal bool WorldAvailable { get; set; } = true;
        internal uint OfflineTransitionStatus { get; set; }
        internal bool FailNextPeerDisconnected { get; set; }
        internal int OfflineTransitionAttempts { get; private set; }
        internal List<(EcsIrBridgeRole Role, ulong Generation)> Transitions { get; } = new();
        internal List<ulong> ConnectedPeers { get; } = new();
        internal ulong LocalClientIdentity { get; private set; }
        internal List<ulong> DisconnectedPeers { get; } = new();
        internal List<(ulong Peer, byte[] Payload)> Inbound { get; } = new();
        internal List<(ulong LeaseId, bool Accepted)> Completions { get; } = new();
        internal List<(ulong RequestId, bool Accepted)> DisconnectCompletions { get; } = new();

        internal void EnqueueOutbound(ulong peer, byte[] payload)
        {
            _outbound.AddLast((peer, payload));
        }

        internal void RequestDisconnect(ulong peer)
        {
            _disconnectRequests.AddLast((_nextDisconnectRequestId++, peer));
        }

        internal void QueueInboundStatus(NetError error)
        {
            _inboundStatuses.Enqueue((uint)error);
        }

        internal void SaturateInboundPeer(ulong peer)
        {
            _saturatedInboundPeers.Add(peer);
        }

        public uint SetSession(EcsIrBridgeRole role)
        {
            if (role == EcsIrBridgeRole.Offline)
            {
                OfflineTransitionAttempts++;
                if (OfflineTransitionStatus != (uint)NetError.None)
                    return OfflineTransitionStatus;
            }
            ulong generation = Transitions.Count == 0 ? 1 : checked(Transitions[^1].Generation + 1);
            Transitions.Add((role, generation));
            ConnectedPeers.Clear();
            LocalClientIdentity = 0;
            DisconnectedPeers.Clear();
            Inbound.Clear();
            _outbound.Clear();
            _disconnectRequests.Clear();
            _inboundStatuses.Clear();
            _saturatedInboundPeers.Clear();
            _activeLease = null;
            _activeDisconnectLease = null;
            return 0;
        }

        public uint PeerConnected(ulong peer, ulong localClient)
        {
            LocalClientIdentity = localClient;
            ConnectedPeers.Add(peer);
            return 0;
        }

        public uint PeerDisconnected(ulong peer)
        {
            if (FailNextPeerDisconnected)
            {
                FailNextPeerDisconnected = false;
                return (uint)NetError.WorldUnavailable;
            }
            DisconnectedPeers.Add(peer);
            return 0;
        }

        public uint LeaseDisconnect(out FfiReplicationBridgeDisconnectLease lease)
        {
            if (_activeDisconnectLease.HasValue)
            {
                lease = default;
                return (uint)NetError.Backpressure;
            }
            LinkedListNode<(ulong RequestId, ulong Peer)>? node = _disconnectRequests.First;
            if (node is null)
            {
                lease = default;
                return 0;
            }

            _disconnectRequests.RemoveFirst();
            _activeDisconnectLease = node.Value;
            lease = new FfiReplicationBridgeDisconnectLease
            {
                RequestId = node.Value.RequestId,
                Peer = node.Value.Peer,
            };
            return 0;
        }

        public uint CompleteDisconnect(ulong requestId, bool accepted)
        {
            if (!_activeDisconnectLease.HasValue
                || _activeDisconnectLease.Value.RequestId != requestId)
            {
                return (uint)NetError.Conflict;
            }
            (ulong _, ulong peer) = _activeDisconnectLease.Value;
            _activeDisconnectLease = null;
            DisconnectCompletions.Add((requestId, accepted));
            if (!accepted)
                _disconnectRequests.AddFirst((requestId, peer));
            return 0;
        }

        public uint PushInbound(ulong peer, ReadOnlySpan<byte> payload)
        {
            if (_saturatedInboundPeers.Remove(peer))
            {
                RequestDisconnect(peer);
                return 0;
            }
            if (_inboundStatuses.TryDequeue(out uint status)
                && status != (uint)NetError.None)
            {
                return status;
            }
            Inbound.Add((peer, payload.ToArray()));
            return 0;
        }

        public uint OutboundNextLength(out int length)
        {
            if (_activeLease.HasValue)
            {
                length = -1;
                return (uint)NetError.Backpressure;
            }
            length = _outbound.First?.Value.Payload.Length ?? -1;
            return 0;
        }

        public uint LeaseOutbound(
            byte[] payload,
            int capacity,
            out FfiReplicationBridgeLease lease)
        {
            if (_activeLease.HasValue)
            {
                lease = default;
                return (uint)NetError.Backpressure;
            }
            LinkedListNode<(ulong Peer, byte[] Payload)>? node = _outbound.First;
            if (node is null)
            {
                lease = default;
                return 0;
            }
            if (capacity < node.Value.Payload.Length)
            {
                lease = default;
                return (uint)NetError.Backpressure;
            }

            _outbound.RemoveFirst();
            node.Value.Payload.CopyTo(payload, 0);
            ulong leaseId = _nextLeaseId++;
            _activeLease = (leaseId, node.Value.Peer, node.Value.Payload);
            lease = new FfiReplicationBridgeLease
            {
                LeaseId = leaseId,
                Peer = node.Value.Peer,
                PayloadLen = node.Value.Payload.Length,
            };
            return 0;
        }

        public uint CompleteOutbound(ulong leaseId, bool accepted)
        {
            if (!_activeLease.HasValue || _activeLease.Value.LeaseId != leaseId)
                return (uint)NetError.Conflict;
            (ulong _, ulong peer, byte[] payload) = _activeLease.Value;
            _activeLease = null;
            Completions.Add((leaseId, accepted));
            if (!accepted)
                _outbound.AddFirst((peer, payload));
            return 0;
        }
    }

    private sealed class EcsIrFakeBackend : INetBackend, IManagedNetEventSource
    {
        private readonly Queue<NetLifecycleEvent> _events = new();
        private readonly Dictionary<ulong, Queue<(ulong Peer, byte[] Payload)>> _inboxes = new();
        private readonly HashSet<ClientId> _connections = new();

        internal List<(ulong TypeId, ChannelKind Channel)> RegisteredSendTypes { get; } = new();
        internal List<(ulong TypeId, ChannelKind Channel)> RegisteredReceiveTypes { get; } = new();
        internal List<(ulong Peer, byte[] Payload)> Sent { get; } = new();
        internal List<ulong> DisconnectCalls { get; } = new();
        internal bool FailNextSend { get; set; }
        internal bool FailNextDisconnect { get; set; }
        internal bool ReturnNotConnectedForUnknownPeer { get; set; } = true;
        internal int StopCalls { get; private set; }
        internal ClientId LocalIdentity { get; set; } = new(99);

        public NetworkTransportKind Kind => NetworkTransportKind.WebSocket;
        public ClientId LocalClientId => LocalIdentity;
        public ulong DroppedEventCount { get; private set; }

        internal void QueueConnected(ulong peer)
        {
            _connections.Add(new ClientId(peer));
            _events.Enqueue(new NetLifecycleEvent(
                NetLifecycleEventKind.Connected,
                new ClientId(peer),
                HasConnection: true,
                DisconnectReason: 0));
        }

        internal void QueueDisconnected(ulong peer)
        {
            _connections.Remove(new ClientId(peer));
            _events.Enqueue(new NetLifecycleEvent(
                NetLifecycleEventKind.Disconnected,
                new ClientId(peer),
                HasConnection: true,
                DisconnectReason: 1));
        }

        internal void AddConnectionWithoutEvent(ulong peer)
        {
            _connections.Add(new ClientId(peer));
            DroppedEventCount++;
        }

        internal void RemoveConnectionWithoutEvent(ulong peer)
        {
            _connections.Remove(new ClientId(peer));
            DroppedEventCount++;
        }

        internal void QueueInbound(ulong typeId, ulong peer, byte[] payload)
        {
            if (!_inboxes.TryGetValue(typeId, out Queue<(ulong Peer, byte[] Payload)>? inbox))
            {
                inbox = new Queue<(ulong Peer, byte[] Payload)>();
                _inboxes[typeId] = inbox;
            }
            inbox.Enqueue((peer, payload));
        }

        public void Tick() { }
        public void Listen(NetworkServerOptions options) { }
        public ClientId Connect(NetworkClientOptions options) => new(1);
        public void Disconnect(ClientId conn)
        {
            DisconnectCalls.Add(conn.Raw);
            if (FailNextDisconnect)
            {
                FailNextDisconnect = false;
                throw new NetException("injected backpressure", NetError.Backpressure);
            }
            if (!_connections.Remove(conn) && ReturnNotConnectedForUnknownPeer)
                throw new NetException("peer is already disconnected", NetError.NotConnected);
        }
        public IReadOnlyCollection<ClientId> ConnectionsSnapshot() => _connections.ToArray();
        public void Stop()
        {
            StopCalls++;
            _connections.Clear();
            _events.Clear();
            _inboxes.Clear();
        }

        public void RegisterSend(ulong typeId, ChannelKind channel)
        {
            if (!RegisteredSendTypes.Contains((typeId, channel)))
                RegisteredSendTypes.Add((typeId, channel));
        }

        public void RegisterRecv(ulong typeId, ChannelKind channel)
        {
            if (!RegisteredReceiveTypes.Contains((typeId, channel)))
                RegisteredReceiveTypes.Add((typeId, channel));
            if (!_inboxes.ContainsKey(typeId))
                _inboxes[typeId] = new Queue<(ulong Peer, byte[] Payload)>();
        }

        public void SendBytes(
            ClientId target,
            ulong typeId,
            ChannelKind channel,
            ReadOnlySpan<byte> payload)
        {
            Sent.Add((target.Raw, payload.ToArray()));
            if (FailNextSend)
            {
                FailNextSend = false;
                throw new NetException("injected backpressure", NetError.Backpressure);
            }
        }

        public void BroadcastBytes(
            ulong typeId,
            ChannelKind channel,
            ReadOnlySpan<byte> payload)
        {
        }

        public uint RpcSend(
            ulong typeId,
            byte targetKind,
            ulong targetConn,
            ReadOnlySpan<byte> payload) => 0;

        public int DrainEvents(Span<NetLifecycleEvent> destination)
        {
            int written = 0;
            while (written < destination.Length && _events.Count != 0)
            {
                destination[written] = _events.Dequeue();
                written++;
            }
            return written;
        }

        public int InboxLen(ulong typeId) =>
            _inboxes.TryGetValue(typeId, out Queue<(ulong Peer, byte[] Payload)>? inbox)
                ? inbox.Count
                : 0;

        public int InboxNextPayloadLen(ulong typeId) =>
            _inboxes.TryGetValue(typeId, out Queue<(ulong Peer, byte[] Payload)>? inbox)
                && inbox.TryPeek(out (ulong Peer, byte[] Payload) next)
                    ? next.Payload.Length
                    : 0;

        public int DrainInbox(
            ulong typeId,
            FfiRawIncoming[] records,
            int recordCapacity,
            byte[] payloadBuffer,
            int payloadCapacity,
            out int payloadUsed)
        {
            payloadUsed = 0;
            if (!_inboxes.TryGetValue(typeId, out Queue<(ulong Peer, byte[] Payload)>? inbox))
                return 0;
            int written = 0;
            while (written < recordCapacity
                && inbox.TryPeek(out (ulong Peer, byte[] Payload) next)
                && next.Payload.Length <= payloadCapacity - payloadUsed)
            {
                inbox.Dequeue();
                next.Payload.CopyTo(payloadBuffer, payloadUsed);
                records[written] = new FfiRawIncoming
                {
                    From = next.Peer,
                    Channel = (byte)ChannelKind.ReliableOrdered,
                    PayloadOffset = (uint)payloadUsed,
                    PayloadLen = (uint)next.Payload.Length,
                };
                payloadUsed += next.Payload.Length;
                written++;
            }
            return written;
        }

        public bool TryGetAuthenticatedIdentity(
            ClientId client,
            out JoinTicketIdentity? identity)
        {
            identity = null;
            return false;
        }

        public void Dispose() { }
    }

    private static ushort PickFreePort(IEnumerable<ushort>? candidates = null)
    {
        foreach (ushort candidate in candidates ?? Enumerable.Repeat((ushort)0, 32))
        {
            try
            {
                using var udp = new UdpClient(new IPEndPoint(IPAddress.Loopback, candidate));
                ushort port = (ushort)((IPEndPoint)udp.Client.LocalEndPoint!).Port;
                using var tcp = new TcpListener(IPAddress.Loopback, port);
                tcp.Start();
                return port;
            }
            catch (SocketException error) when (error.SocketErrorCode is
                SocketError.AddressAlreadyInUse or SocketError.AccessDenied)
            {
            }
        }
        throw new InvalidOperationException("No loopback port is available for both TCP and UDP.");
    }
}

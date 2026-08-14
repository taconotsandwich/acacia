using System.Buffers.Binary;
using System.Collections.Generic;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Networking;

internal sealed partial class ManagedWebSocketNetBackend
{
    private sealed class Peer
    {
        private readonly object _sendQueueLock = new();
        private readonly Queue<SharedOutboundFrame> _sendQueue = new();
        private readonly CancellationTokenSource _sendCancellation;
        private readonly CancellationToken _sendToken;
        private readonly TaskCompletionSource<bool> _removed = new(
            TaskCreationOptions.RunContinuationsAsynchronously);
        private int _sendCancellationDisposed;
        private int _localDisconnectStarted;
        private bool _sendPumpActive;
        private int _pendingSendCount;
        private int _pendingSendBytes;

        public Peer(
            ClientId id,
            WebSocket socket,
            long generation,
            CancellationToken cancellationToken,
            JoinTicketIdentity? identity)
        {
            Id = id;
            Socket = socket;
            Generation = generation;
            _sendCancellation = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
            _sendToken = _sendCancellation.Token;
            Identity = identity;
        }

        public ClientId Id { get; }
        public WebSocket Socket { get; }
        public long Generation { get; }
        public CancellationToken CancellationToken => _sendToken;
        public JoinTicketIdentity? Identity { get; }
        public bool IsLocalDisconnectStarted => Volatile.Read(ref _localDisconnectStarted) != 0;
        public Task Removed => _removed.Task;

        public bool TryBeginLocalDisconnect() =>
            Interlocked.CompareExchange(ref _localDisconnectStarted, 1, 0) == 0;

        public void MarkRemoved() => _removed.TrySetResult(true);

        public bool CanEnqueueSend(int payloadBytes)
        {
            lock (_sendQueueLock)
            {
                return !IsLocalDisconnectStarted
                    && !_sendToken.IsCancellationRequested
                    && _pendingSendCount < MaxPendingSendCount
                    && payloadBytes <= MaxPendingSendBytes - _pendingSendBytes;
            }
        }

        public bool EnqueueReservedSend(SharedOutboundFrame frame)
        {
            lock (_sendQueueLock)
            {
                if (_pendingSendCount >= MaxPendingSendCount
                    || frame.PayloadBytes > MaxPendingSendBytes - _pendingSendBytes)
                {
                    throw new InvalidOperationException("WebSocket peer send reservation changed during enqueue.");
                }
                _sendQueue.Enqueue(frame);
                _pendingSendCount++;
                _pendingSendBytes += frame.PayloadBytes;
                if (_sendPumpActive)
                    return false;
                _sendPumpActive = true;
                return true;
            }
        }

        public bool TryDequeueSend(out SharedOutboundFrame frame)
        {
            lock (_sendQueueLock)
            {
                if (_sendQueue.Count == 0)
                {
                    _sendPumpActive = false;
                    frame = null!;
                    return false;
                }
                frame = _sendQueue.Dequeue();
                return true;
            }
        }

        public void CompleteSend(int payloadBytes)
        {
            lock (_sendQueueLock)
            {
                if (_pendingSendCount <= 0
                    || payloadBytes < 0
                    || payloadBytes > _pendingSendBytes)
                {
                    throw new InvalidOperationException("WebSocket peer send accounting underflowed.");
                }
                _pendingSendCount--;
                _pendingSendBytes -= payloadBytes;
            }
        }

        public IReadOnlyList<SharedOutboundFrame> StopSendPumpAndDrain()
        {
            lock (_sendQueueLock)
            {
                _sendPumpActive = false;
                if (_sendQueue.Count == 0)
                    return Array.Empty<SharedOutboundFrame>();
                var discarded = new List<SharedOutboundFrame>(_sendQueue.Count);
                while (_sendQueue.TryDequeue(out SharedOutboundFrame? frame))
                {
                    _pendingSendCount--;
                    _pendingSendBytes -= frame.PayloadBytes;
                    discarded.Add(frame);
                }
                return discarded;
            }
        }

        public void CancelSends()
        {
            if (Interlocked.Exchange(ref _sendCancellationDisposed, 1) != 0)
                return;
            try { _sendCancellation.Cancel(); }
            finally { _sendCancellation.Dispose(); }
        }
    }

    private sealed class SharedOutboundFrame
    {
        private int _remainingRecipients;

        public SharedOutboundFrame(byte[] bytes, int payloadBytes, int recipientCount)
        {
            Bytes = bytes;
            PayloadBytes = payloadBytes;
            _remainingRecipients = recipientCount;
        }

        public byte[] Bytes { get; }
        public int PayloadBytes { get; }

        public void Release(ManagedWebSocketBudget budget)
        {
            int remaining = Interlocked.Decrement(ref _remainingRecipients);
            if (remaining < 0)
                throw new InvalidOperationException("WebSocket shared frame was released more than once.");
            budget.ReleaseOutboundRecipient(Bytes.Length, releaseFrame: remaining == 0);
        }
    }

    private enum IncomingEnqueueResult
    {
        Accepted,
        PeerCapacity,
        GlobalCapacity,
        StalePeer,
    }

    private readonly record struct PeerInboxUsage(int MessageCount, int PayloadBytes);

    private readonly record struct ManagedIncoming(ClientId From, ChannelKind Channel, byte[] Payload);

    private sealed class NetworkAuthenticationRejectedException : Exception
    {
    }
}

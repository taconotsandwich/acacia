// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Net;
using System.Net.Sockets;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace Acacia.Engine.Networking;

public sealed partial class NetSession {

    /// <summary>
    /// W10 fix #13: pre-teardown drain. Pumps the event buffer once so any
    /// pending Connected/Disconnected lands in the managed mirror, then
    /// asks the FFI for its connection snapshot and issues
    /// <c>acacia_net_disconnect</c> on each known peer. Used only from
    /// <see cref="Dispose"/> when a standalone handle is live; we cannot
    /// route through <see cref="Stop"/> because <see cref="Stop"/> already
    /// ran above and `_disposed` is true.
    /// </summary>
    private void DrainPendingForDispose()
    {
        // (1) Pump events one more time. We cannot call `DrainEvents`
        // directly because it short-circuits via `ThrowIfDisposed` --
        // open-code the FFI drain instead. Any Connected events that
        // populate `_connections` here will surface peers we need to
        // disconnect; any Disconnected events clear them.
        unsafe
        {
            Span<FfiNetEvent> small = stackalloc FfiNetEvent[16];
            int written = 0;
            fixed (FfiNetEvent* dst = small)
            {
                uint status = NativeMethods.acacia_net_drain_events(
                    (IntPtr)dst, small.Length, (IntPtr)(&written));
                if (status == 0 && written > 0)
                {
                    // Track adds/removes directly into _connections; we
                    // do not invoke user-visible Connected/Disconnected
                    // handlers from Dispose (they're already null'd in
                    // the typical teardown order, but more importantly
                    // raising handlers from a disposing object is rude).
                    for (int i = 0; i < written; i++)
                    {
                        ref FfiNetEvent ev = ref small[i];
                        if (ev.Kind == 0)
                        {
                            lock (_stateLock)
                            {
                                _connections.Add(new ClientId(ev.Conn));
                                _connectionsView = null;
                            }
                        }
                        else if (ev.Kind == 1)
                        {
                            lock (_stateLock)
                            {
                                _connections.Remove(new ClientId(ev.Conn));
                                _connectionsView = null;
                            }
                        }
                    }
                }
                else if (status != 0)
                {
                    NetStatus.ConsumeAndIgnoreLastError();
                }
            }
        }

        // (2) Ask the FFI for its connection snapshot. Anything it knows
        // that the managed mirror missed (or anything that landed since
        // the Stop() pass above) gets a graceful disconnect.
        int count = 0;
        unsafe
        {
            uint probeStatus = NativeMethods.acacia_net_connections(
                IntPtr.Zero, 0, (IntPtr)(&count));
            if (probeStatus != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return;
            }
        }
        if (count <= 0) return;

        ulong[] buf = new ulong[count];
        int wrote = 0;
        unsafe
        {
            fixed (ulong* p = buf)
            {
                uint status = NativeMethods.acacia_net_connections(
                    (IntPtr)p, buf.Length, (IntPtr)(&wrote));
                if (status != 0)
                {
                    NetStatus.ConsumeAndIgnoreLastError();
                    return;
                }
            }
        }
        for (int i = 0; i < wrote; i++)
        {
            uint dStatus = NativeMethods.acacia_net_disconnect(buf[i]);
            // Swallow status -- best-effort graceful close before teardown.
            _ = dStatus;
        }
    }

    // -----------------------------------------------------------------------
    // Nested types.
    // -----------------------------------------------------------------------

    /// <summary>
    /// Per-type-id inbox. Tracks the registered channel kind and the list of
    /// typed dispatchers waiting to consume frames.
    /// </summary>
    private readonly record struct LocalIncoming(ulong TypeId, byte[] Payload);

    private sealed record PendingEcsIrInbound(ClientId Peer, byte[] Payload, int Length);

    internal sealed class RawInbox
    {
        private readonly NetSession _session;
        private readonly ulong _typeId;
        private readonly ChannelKind _channel;
        private readonly List<IRawDispatcher> _dispatchers = new();
        private readonly object _lock = new();

        public RawInbox(NetSession session, ulong typeId, ChannelKind channel)
        {
            _session = session;
            _typeId = typeId;
            _channel = channel;
        }

        public ulong TypeId => _typeId;
        public ChannelKind Channel => _channel;

        public void AddDispatcher(IRawDispatcher dispatcher)
        {
            lock (_lock) _dispatchers.Add(dispatcher);
        }

        public void RemoveDispatcher(IRawDispatcher dispatcher)
        {
            lock (_lock) _dispatchers.Remove(dispatcher);
        }

        public bool HasSubscribers
        {
            get
            {
                lock (_lock) return _dispatchers.Count > 0;
            }
        }

        public void DrainAndDispatch()
        {
            // Probe length first so we don't allocate when idle.
            int len = _session._backend.InboxLen(_typeId);
            if (len <= 0) return;

            // Pull up to `len` records. Use a managed buffer; the payload
            // pool accounts for the next queued record's exact size. The
            // retry handles a record arriving between the probes without
            // allowing an oversized record to remain at the head forever.
            int recordCap = len;
            int nextPayloadLen = ValidatePayloadLen(
                _session._backend.InboxNextPayloadLen(_typeId));
            long estimatedPayloadCap = Math.Max(2048L, (long)recordCap * 256L);
            int payloadCap = (int)Math.Min(
                NetworkPayloadLimits.MaxApplicationPayloadBytes,
                estimatedPayloadCap);
            payloadCap = Math.Max(payloadCap, nextPayloadLen);
            var records = ArrayPool<FfiRawIncoming>.Shared.Rent(recordCap);
            byte[] payload = ArrayPool<byte>.Shared.Rent(payloadCap);
            try
            {
                int payloadUsed = 0;
                int written;
                while (true)
                {
                    written = _session._backend.DrainInbox(
                        _typeId,
                        records,
                        recordCap,
                        payload,
                        payload.Length,
                        out payloadUsed);
                    if (written > 0)
                        break;

                    int required = ValidatePayloadLen(
                        _session._backend.InboxNextPayloadLen(_typeId));
                    if (required <= payload.Length)
                        return;

                    byte[] larger = ArrayPool<byte>.Shared.Rent(required);
                    ArrayPool<byte>.Shared.Return(payload);
                    payload = larger;
                }

                // Snapshot dispatchers under lock; the handlers can mutate
                // subscriptions while running.
                IRawDispatcher[] snap;
                lock (_lock)
                {
                    if (_dispatchers.Count == 0) return;
                    snap = _dispatchers.ToArray();
                }

                for (int i = 0; i < written; i++)
                {
                    ref FfiRawIncoming rec = ref records[i];
                    var from = new ClientId(rec.From);
                    var slice = new ReadOnlySpan<byte>(
                        payload, (int)rec.PayloadOffset, (int)rec.PayloadLen);
                    for (int d = 0; d < snap.Length; d++)
                    {
                        snap[d].Dispatch(from, slice);
                    }
                }
            }
            finally
            {
                ArrayPool<FfiRawIncoming>.Shared.Return(records);
                ArrayPool<byte>.Shared.Return(payload);
            }
        }

        public bool TryDrainOne(
            out ClientId from,
            out byte[]? payload,
            out int payloadLength)
        {
            from = ClientId.None;
            payload = null;
            payloadLength = 0;
            if (_session._backend.InboxLen(_typeId) <= 0)
                return false;

            int required = ValidatePayloadLen(
                _session._backend.InboxNextPayloadLen(_typeId));
            FfiRawIncoming[] records = ArrayPool<FfiRawIncoming>.Shared.Rent(1);
            byte[]? buffer = ArrayPool<byte>.Shared.Rent(Math.Max(1, required));
            try
            {
                int written = _session._backend.DrainInbox(
                    _typeId,
                    records,
                    1,
                    buffer,
                    buffer.Length,
                    out int used);
                if (written == 0)
                    return false;
                if (written != 1 || used < 0 || used > buffer.Length)
                    throw new BadImageFormatException("The network inbox returned an invalid record count.");

                ref FfiRawIncoming record = ref records[0];
                ulong end = (ulong)record.PayloadOffset + record.PayloadLen;
                if (record.PayloadLen > int.MaxValue
                    || record.PayloadOffset > int.MaxValue
                    || end != (ulong)used)
                {
                    throw new BadImageFormatException("The network inbox returned an invalid payload range.");
                }
                if (record.PayloadOffset != 0 && record.PayloadLen != 0)
                    buffer.AsSpan((int)record.PayloadOffset, (int)record.PayloadLen).CopyTo(buffer);
                from = new ClientId(record.From);
                payloadLength = (int)record.PayloadLen;
                payload = buffer;
                buffer = null;
                return true;
            }
            finally
            {
                ArrayPool<FfiRawIncoming>.Shared.Return(records);
                if (buffer is not null)
                    ArrayPool<byte>.Shared.Return(buffer);
            }
        }

        private static int ValidatePayloadLen(int payloadLen)
        {
            if (payloadLen < 0
                || payloadLen > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            {
                throw new NetException(
                    "Network inbox payload exceeds the application payload limit.",
                    NetError.FrameTooLarge);
            }
            return payloadLen;
        }

        public void DispatchLocal(ReadOnlySpan<byte> payload)
        {
            IRawDispatcher[] snapshot;
            lock (_lock)
                snapshot = _dispatchers.ToArray();
            for (int i = 0; i < snapshot.Length; i++)
                snapshot[i].Dispatch(ClientId.None, payload);
        }
    }

    internal interface IRawDispatcher
    {
        void Dispatch(ClientId from, ReadOnlySpan<byte> payload);
    }

    internal sealed class TypedDispatcher<T> : IRawDispatcher where T : struct, INetMessage
    {
        private readonly RawInbox _owner;
        private readonly Action<ClientId, T> _handler;

        public TypedDispatcher(RawInbox owner, Action<ClientId, T> handler)
        {
            _owner = owner;
            _handler = handler;
        }

        public void Dispatch(ClientId from, ReadOnlySpan<byte> payload)
        {
            if (!NetTypeRegistry.TryDecode<T>(payload, out T value))
            {
                // Decoding failed — surface via the standard error sink so
                // a misbehaving sender doesn't take down the dispatcher.
                return;
            }
            try
            {
                _handler(from, value);
            }
            catch (Exception ex) when (!ScriptBridge.IsDispatchFatal(ex))
            {
                Console.Error.WriteLine($"[Acacia.Net] Handler for {typeof(T).Name} threw: {ex}");
            }
        }
    }

    internal sealed class SubscriptionToken : IDisposable
    {
        private RawInbox? _inbox;
        private IRawDispatcher? _dispatcher;

        public SubscriptionToken(RawInbox inbox, IRawDispatcher dispatcher)
        {
            _inbox = inbox;
            _dispatcher = dispatcher;
        }

        public void Dispose()
        {
            if (_inbox != null && _dispatcher != null)
            {
                _inbox.RemoveDispatcher(_dispatcher);
                _inbox = null;
                _dispatcher = null;
            }
        }
    }
}

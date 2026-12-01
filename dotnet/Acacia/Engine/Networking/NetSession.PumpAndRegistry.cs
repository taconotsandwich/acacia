// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

using System.Buffers;
using System.Runtime.CompilerServices;

namespace Acacia.Engine.Networking;

// ---------------------------------------------------------------------------
// Per-tick pump. Drains net events and inbox queues each engine tick.
// Hooked from ScriptBridge.InvokeSwapEvents (see ScriptBridge.cs).
// ---------------------------------------------------------------------------

internal static class NetPump
{
    private static readonly HashSet<NetSession> _sessions = new();
    private static readonly object _lock = new();

    public static void Register(NetSession session)
    {
        lock (_lock)
            _sessions.Add(session);
    }

    public static void Unregister(NetSession session)
    {
        lock (_lock)
            _sessions.Remove(session);
    }

    /// <summary>
    /// Drive one engine tick of the network pumps. Called by the engine
    /// thread from <c>ScriptBridge.InvokeSwapEvents</c>. Safe to call when
    /// no session has been created (no work is done).
    /// </summary>
    internal static void DispatchEngineEvent(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        NetSession[] snapshot;
        lock (_lock)
        {
            if (_sessions.Count == 0) return;
            snapshot = _sessions.ToArray();
        }

        NetLifecycleEvent lifecycleEvent = NetSession.DecodeEngineEvent(in evt, payload);
        foreach (var session in snapshot)
        {
            if (!session.CanReceiveNativeEngineEvent)
                continue;
            try
            {
                session.ApplyLifecycleEvent(in lifecycleEvent);
            }
            catch (Exception ex) when (!ScriptBridge.IsDispatchFatal(ex))
            {
                Console.Error.WriteLine($"[Acacia.Net] Engine event dispatch failed: {ex}");
            }
        }
    }

    internal static void Tick()
    {
        NetSession[] snapshot;
        lock (_lock)
        {
            if (_sessions.Count == 0) return;
            snapshot = _sessions.ToArray();
        }

        foreach (var session in snapshot)
        {
            if (!session.CanPumpOnCurrentThread)
                continue;
            try
            {
                session.DrainEvents();
                session.DrainInboxes();
            }
            catch (Exception ex) when (!ScriptBridge.IsDispatchFatal(ex))
            {
                Console.Error.WriteLine($"[Acacia.Net] Pump tick failed: {ex}");
            }
        }
    }

    internal static NetSession[] TakeAllForPlayExit()
    {
        lock (_lock)
        {
            NetSession[] live = _sessions.ToArray();
            _sessions.Clear();
            return live;
        }
    }

    internal static NetSession[] SnapshotForPlayExit()
    {
        lock (_lock)
            return _sessions.ToArray();
    }

    internal static bool IsEmpty
    {
        get
        {
            lock (_lock)
                return _sessions.Count == 0;
        }
    }
}

// ---------------------------------------------------------------------------
// Status helper.
// ---------------------------------------------------------------------------

internal static class NetStatus
{
    /// <summary>
    /// Throw a typed <see cref="NetException"/> if the FFI returned a
    /// non-zero status. The thread-local error buffer is drained and
    /// attached to the exception's message.
    /// </summary>
    public static void ThrowIfError(uint status, string context)
    {
        if (status == 0) return;
        string detail = TakeLastError() ?? "(no detail)";
        throw new NetException(
            $"{context} failed: status={status} {DescribeStatus(status)} ({detail})",
            (NetError)status);
    }

    public static void ConsumeAndIgnoreLastError()
    {
        // Drain the buffer so subsequent reads don't see stale text.
        _ = TakeLastError();
    }

    private static unsafe string? TakeLastError() =>
        NativeErrors.TakeLastError(&NativeMethods.acacia_net_get_last_error, &NativeMethods.acacia_net_clear_error);

    private static string DescribeStatus(uint status) => status switch
    {
        0 => "Ok",
        4 => "InvalidArgument",
        100 => "Io",
        101 => "Codec",
        102 => "Backpressure",
        103 => "NotConnected",
        104 => "Conflict",
        105 => "Transport",
        106 => "AuthRejected",
        107 => "FrameTooLarge",
        110 => "NetMissing",
        111 => "WorldUnavailable",
        _ => "Unknown",
    };
}

/// <summary>Exception raised when a network FFI call fails.</summary>
public sealed class NetException : Exception
{
    public NetError Error { get; }

    internal NetException(string message, NetError error) : base(message)
    {
        Error = error;
    }
}

// ---------------------------------------------------------------------------
// Typed-message registry. The source generator (sibling W4c) is the
// *primary* writer here: it emits a `ModuleInitializer` that calls
// `NetTypeRegistry.Register<T>(...)` for every `[NetMessage]` struct so the
// type-id, channel, encode, and decode delegates land in the dispatch table
// before any user code runs.
//
// W8.5 fix A1: this type is now `public` (was `internal`) so the generator
// emitted into a *consumer* assembly can call `Register<T>` without needing
// `[InternalsVisibleTo]`. The previous visibility forced
// `Network.Send<UserType>` to throw because the consumer-side generator
// could not register its codec.
// ---------------------------------------------------------------------------

public static class NetTypeRegistry
{
    private sealed class Entry
    {
        public ulong TypeId;
        public ChannelKind Channel;
        public Delegate? EncodeFn;   // EncodeDelegate<T>
        public Delegate? DecodeFn;   // DecodeDelegate<T>
        public int EncodeBufferHint;
    }

    public delegate int EncodeDelegate<T>(in T value, Span<byte> destination)
        where T : struct, INetMessage;

    public delegate bool DecodeDelegate<T>(ReadOnlySpan<byte> payload, out T value)
        where T : struct, INetMessage;

    private static readonly ConditionalWeakTable<Type, Entry> _byType = new();
    private static readonly object _lock = new();

    /// <summary>
    /// Source-generator entry point. Called from a per-type
    /// <c>ModuleInitializer</c> emitted alongside the user's
    /// <c>[NetMessage]</c> struct.
    /// </summary>
    public static void Register<T>(
        ulong typeId,
        ChannelKind channel,
        EncodeDelegate<T> encode,
        DecodeDelegate<T> decode,
        int encodeBufferHint)
        where T : struct, INetMessage
    {
        var entry = new Entry
        {
            TypeId = typeId,
            Channel = channel,
            EncodeFn = encode,
            DecodeFn = decode,
            EncodeBufferHint = encodeBufferHint,
        };
        lock (_lock)
        {
            Type messageType = typeof(T);
            _byType.Remove(messageType);
            _byType.Add(messageType, entry);
        }

        // Native send registration requires an active runtime/world pointer,
        // so it is performed by NetSession at send time rather than from this
        // generator-driven module initializer path.
    }

    public static ulong GetTypeId<T>() where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry. " +
                "Mark the type [NetMessage] and rebuild so the source generator emits its registration.");
        return entry.TypeId;
    }

    public static ChannelKind GetChannel<T>() where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry.");
        return entry.Channel;
    }

    public static int EncodeBufferHint<T>() where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>();
        return entry?.EncodeBufferHint ?? 256;
    }

    public static int Encode<T>(in T value, Span<byte> destination)
        where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry.");
        if (entry.EncodeFn is not EncodeDelegate<T> typed)
            throw new InvalidOperationException(
                $"Encode delegate for {typeof(T).FullName} has the wrong shape.");
        return typed(in value, destination);
    }

    public static bool TryDecode<T>(ReadOnlySpan<byte> payload, out T value)
        where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>();
        if (entry?.DecodeFn is DecodeDelegate<T> typed)
        {
            try
            {
                return typed(payload, out value);
            }
            catch (InvalidOperationException)
            {
                value = default;
                return false;
            }
        }
        value = default;
        return false;
    }

    private static Entry? GetEntry<T>() where T : struct, INetMessage
    {
        return _byType.TryGetValue(typeof(T), out Entry? entry) ? entry : null;
    }
}

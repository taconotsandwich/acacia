// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

using System.Runtime.CompilerServices;

namespace Acacia.Engine.Networking;

public static class NetTypeRegistry
{
    private sealed class Entry
    {
        public ulong TypeId;
        public ChannelKind Channel;
        public Delegate? EncodeFn; // EncodeDelegate<T>
        public Delegate? DecodeFn; // DecodeDelegate<T>
        public int EncodeBufferHint;
    }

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
        int encodeBufferHint
    )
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

    public static ulong GetTypeId<T>()
        where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry. "
                    + "Mark the type [NetMessage] and rebuild so the source generator emits its registration."
            );
        return entry.TypeId;
    }

    public static ChannelKind GetChannel<T>()
        where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry."
            );
        return entry.Channel;
    }

    public static int EncodeBufferHint<T>()
        where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>();
        return entry?.EncodeBufferHint ?? 256;
    }

    public static int Encode<T>(in T value, Span<byte> destination)
        where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry."
            );
        if (entry.EncodeFn is not EncodeDelegate<T> typed)
            throw new InvalidOperationException($"Encode delegate for {typeof(T).FullName} has the wrong shape.");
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

    private static Entry? GetEntry<T>()
        where T : struct, INetMessage
    {
        return _byType.TryGetValue(typeof(T), out Entry? entry) ? entry : null;
    }
}

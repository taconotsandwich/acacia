using System.ComponentModel;
using System.Runtime.CompilerServices;
using Acacia.Engine.Networking;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// The type id, channel and codec of every <c>[NetMessage]</c> struct. Generated code registers them, and
/// <see cref="NetSession"/> reads them to send and receive typed messages.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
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

    private static readonly ConditionalWeakTable<Type, Entry> ByType = new();
    private static readonly object Lock = new();

    /// <summary>
    /// Registers a message type, replacing an earlier registration of it. Generated code calls this from the
    /// module initializer of the assembly that declares the <c>[NetMessage]</c> struct.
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
        lock (Lock)
        {
            Type messageType = typeof(T);
            ByType.Remove(messageType);
            ByType.Add(messageType, entry);
        }

        // Native send registration requires an active runtime/world pointer,
        // so it is performed by NetSession at send time rather than from this
        // generator-driven module initializer path.
    }

    internal static ulong GetTypeId<T>()
        where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry. "
                    + "Mark the type [NetMessage] and rebuild so the source generator emits its registration."
            );
        return entry.TypeId;
    }

    internal static ChannelKind GetChannel<T>()
        where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry."
            );
        return entry.Channel;
    }

    internal static int EncodeBufferHint<T>()
        where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>();
        return entry?.EncodeBufferHint ?? 256;
    }

    internal static int Encode<T>(in T value, Span<byte> destination)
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

    internal static bool TryDecode<T>(ReadOnlySpan<byte> payload, out T value)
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
        return ByType.TryGetValue(typeof(T), out Entry? entry) ? entry : null;
    }
}

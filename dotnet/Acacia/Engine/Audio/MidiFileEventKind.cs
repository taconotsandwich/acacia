#nullable enable

namespace Acacia.Engine.Audio;

/// <summary>What a MIDI file event holds.</summary>
public abstract record MidiFileEventKind
{
    private MidiFileEventKind() { }

    /// <summary>A channel message.</summary>
    public sealed record Channel(MidiMessage Message) : MidiFileEventKind;

    /// <summary>
    /// The exact payload of a system exclusive packet. One that starts a message sends F0 before the payload; a
    /// continuation or an escape sends only the payload. A packet need not hold a complete MIDI message, and its
    /// timing must be preserved.
    /// </summary>
    public sealed record SystemExclusive(bool StartsMessage, ReadOnlyMemory<byte> Data) : MidiFileEventKind
    {
        public bool Equals(SystemExclusive? other) =>
            other is not null && StartsMessage == other.StartsMessage && Data.Span.SequenceEqual(other.Data.Span);

        public override int GetHashCode() => HashCode.Combine(StartsMessage, Hash(Data.Span));
    }

    /// <summary>A meta event, unknown types and uninterpreted text bytes among them.</summary>
    public sealed record Meta(byte Kind, ReadOnlyMemory<byte> Data) : MidiFileEventKind
    {
        public bool Equals(Meta? other) =>
            other is not null && Kind == other.Kind && Data.Span.SequenceEqual(other.Data.Span);

        public override int GetHashCode() => HashCode.Combine(Kind, Hash(Data.Span));
    }

    internal static MidiFileEventKind FromNative(byte kind, byte detail, byte[] bytes) =>
        kind switch
        {
            0 => new Channel(MidiMessage.FromNative(bytes)),
            1 => new SystemExclusive(detail != 0, bytes),
            2 => new Meta(detail, bytes),
            _ => throw new InvalidOperationException("Unknown MIDI file event."),
        };

    private static int Hash(ReadOnlySpan<byte> data)
    {
        HashCode hash = new();
        hash.AddBytes(data);
        return hash.ToHashCode();
    }
}

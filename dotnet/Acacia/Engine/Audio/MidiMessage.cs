#nullable enable

namespace Acacia.Engine.Audio;

/// <summary>One complete MIDI 1.0 message, with owned immutable bytes.</summary>
public sealed class MidiMessage : IEquatable<MidiMessage>
{
    public static int MaxBytes => ByteLimit;
    private const int ByteLimit = 1_048_576;
    private readonly byte[] _bytes;
    public ReadOnlySpan<byte> Bytes => _bytes;
    public byte Status => _bytes[0];
    public byte? Channel => Status < 0xf0 ? (byte)(Status & 15) : null;
    public bool IsSysEx => Status == 0xf0;

    public unsafe MidiMessage(ReadOnlySpan<byte> bytes)
    {
        AudioGuards.RequireParameter(
            bytes.Length is >= 1 and <= ByteLimit,
            "MIDI",
            "message length must be 1..=1048576 bytes"
        );
        _bytes = bytes.ToArray();
        fixed (byte* data = _bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_message_validate((IntPtr)data, _bytes.Length),
                "Invalid MIDI message"
            );
    }

    private MidiMessage(byte[] bytes) => _bytes = bytes;

    internal static MidiMessage FromNative(byte[] bytes) => new(bytes);

    public bool Equals(MidiMessage? other) => other is not null && Bytes.SequenceEqual(other.Bytes);

    public override bool Equals(object? obj) => Equals(obj as MidiMessage);

    public override int GetHashCode()
    {
        HashCode hash = new();
        hash.AddBytes(_bytes);
        return hash.ToHashCode();
    }

    public byte[] ToArray() => (byte[])_bytes.Clone();
}

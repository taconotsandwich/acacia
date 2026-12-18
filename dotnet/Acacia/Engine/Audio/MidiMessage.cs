namespace Acacia.Engine.Audio;

/// <summary>One complete MIDI 1.0 message, with owned immutable bytes.</summary>
public sealed class MidiMessage
{
    public const int MaxBytes = 1_048_576;
    private readonly byte[] _bytes;
    public ReadOnlySpan<byte> Bytes => _bytes;
    public byte Status => _bytes[0];
    public byte? Channel => Status < 0xf0 ? (byte)(Status & 15) : null;
    public bool IsSysEx => Status == 0xf0;

    public unsafe MidiMessage(ReadOnlySpan<byte> bytes)
    {
        if (bytes.Length is 0 or > MaxBytes)
            throw new ArgumentOutOfRangeException(nameof(bytes));
        _bytes = bytes.ToArray();
        fixed (byte* data = _bytes)
        {
            StatusCode status = NativeMethods.acacia_audio_midi_message_validate((IntPtr)data, _bytes.Length);
            if (status != StatusCode.Ok)
                throw new ArgumentException(NativeErrors.Describe("Invalid MIDI message", status), nameof(bytes));
        }
    }

    private MidiMessage(byte[] bytes) => _bytes = bytes;

    internal static MidiMessage FromNative(byte[] bytes) => new(bytes);

    public byte[] ToArray() => (byte[])_bytes.Clone();
}

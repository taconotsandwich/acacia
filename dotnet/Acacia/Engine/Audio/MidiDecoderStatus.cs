namespace Acacia.Engine.Audio;

public readonly record struct MidiDecoderStatus(ulong Messages, ulong Malformed, ulong Oversized, uint PartialBytes)
{
    internal static MidiDecoderStatus FromNative(FfiMidiDecoderStatus value) =>
        new(value.Messages, value.Malformed, value.Oversized, value.PartialBytes);
}

namespace Acacia.Engine.Audio;

public readonly record struct MidiDecoderStatus(long Messages, long Malformed, long Oversized, int PartialBytes)
{
    internal static MidiDecoderStatus FromNative(FfiMidiDecoderStatus value) =>
        new((long)value.Messages, (long)value.Malformed, (long)value.Oversized, (int)value.PartialBytes);
}

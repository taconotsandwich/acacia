namespace Acacia.Engine.Audio;

public readonly record struct MidiFileTimelineInfo(
    ulong DurationFrames,
    int SampleRate,
    int EventCount,
    ushort Sequence
)
{
    internal static MidiFileTimelineInfo FromNative(FfiMidiFileTimelineInfo value) =>
        new(value.DurationFrames, (int)value.SampleRate, (int)value.EventCount, value.Sequence);
}

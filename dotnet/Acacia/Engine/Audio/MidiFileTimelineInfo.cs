namespace Acacia.Engine.Audio;

public readonly record struct MidiFileTimelineInfo(
    ulong DurationFrames,
    uint SampleRate,
    uint EventCount,
    ushort Sequence
)
{
    internal static MidiFileTimelineInfo FromNative(FfiMidiFileTimelineInfo value) =>
        new(value.DurationFrames, value.SampleRate, value.EventCount, value.Sequence);
}

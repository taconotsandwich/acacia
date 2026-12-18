namespace Acacia.Engine.Audio;

public readonly record struct MidiFileDispatchInfo(
    ulong ScheduledSample,
    ulong ActualSample,
    ulong Iteration,
    MidiFileTimedInfo Timed
)
{
    internal static MidiFileDispatchInfo FromNative(FfiMidiFileDispatchInfo value) =>
        new(value.ScheduledSample, value.ActualSample, value.Iteration, MidiFileTimedInfo.FromNative(value.Timed));
}

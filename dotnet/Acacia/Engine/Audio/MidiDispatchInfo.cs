namespace Acacia.Engine.Audio;

public readonly record struct MidiDispatchInfo(
    MidiScheduleId Id,
    ulong ScheduledSample,
    ulong ActualSample,
    uint ByteCount
)
{
    internal static MidiDispatchInfo FromNative(FfiMidiDispatchInfo value) =>
        new(new(value.Id), value.ScheduledSample, value.ActualSample, value.ByteCount);
}

namespace Acacia.Engine.Audio;

public readonly record struct MidiDispatchInfo(
    MidiScheduleId Id,
    ulong ScheduledSample,
    ulong ActualSample,
    int ByteCount
)
{
    internal static MidiDispatchInfo FromNative(FfiMidiDispatchInfo value) =>
        new(new(value.Id), value.ScheduledSample, value.ActualSample, (int)value.ByteCount);
}

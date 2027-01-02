namespace Acacia.Engine.Audio;

public readonly record struct MidiQueueStatus(
    int Pending,
    long PendingBytes,
    long Accepted,
    long Dispatched,
    long Cancelled,
    long Rejected,
    long Late,
    bool Active
)
{
    internal static MidiQueueStatus FromNative(FfiMidiQueueStatus value) =>
        new(
            (int)value.Pending,
            (long)value.PendingBytes,
            (long)value.Accepted,
            (long)value.Dispatched,
            (long)value.Cancelled,
            (long)value.Rejected,
            (long)value.Late,
            value.Active != 0
        );
}

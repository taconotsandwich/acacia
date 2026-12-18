namespace Acacia.Engine.Audio;

public readonly record struct MidiQueueStatus(
    uint Pending,
    ulong PendingBytes,
    ulong Accepted,
    ulong Dispatched,
    ulong Cancelled,
    ulong Rejected,
    ulong Late,
    bool Active
)
{
    internal static MidiQueueStatus FromNative(FfiMidiQueueStatus value) =>
        new(
            value.Pending,
            value.PendingBytes,
            value.Accepted,
            value.Dispatched,
            value.Cancelled,
            value.Rejected,
            value.Late,
            value.Active != 0
        );
}

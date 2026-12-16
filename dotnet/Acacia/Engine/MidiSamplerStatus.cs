namespace Acacia.Engine;

internal readonly record struct MidiSamplerStatus(
    ulong PositionFrames,
    ulong LoopCount,
    uint ActiveNotes,
    uint PendingMessages,
    ulong Messages,
    ulong UnsupportedMessages,
    ulong MalformedMessages,
    ulong OversizedMessages,
    ulong StolenNotes,
    ulong DroppedNotes,
    ulong UnmappedNotes,
    ulong RejectedMessages,
    ulong LateMessages
)
{
    internal static MidiSamplerStatus FromNative(FfiMidiSamplerStatus value) =>
        new(
            value.PositionFrames,
            value.LoopCount,
            value.ActiveNotes,
            value.PendingMessages,
            value.Messages,
            value.UnsupportedMessages,
            value.MalformedMessages,
            value.OversizedMessages,
            value.StolenNotes,
            value.DroppedNotes,
            value.UnmappedNotes,
            value.RejectedMessages,
            value.LateMessages
        );
}

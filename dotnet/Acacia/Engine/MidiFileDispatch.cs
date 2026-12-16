namespace Acacia.Engine;

public sealed record MidiFileDispatch(
    ulong ScheduledSample,
    ulong ActualSample,
    ulong Iteration,
    MidiFileTimedEvent Event
);

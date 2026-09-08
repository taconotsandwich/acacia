namespace Acacia.Engine;

public readonly record struct AudioDiagnostics(
    ulong VoicesRejected,
    ulong ScheduledRejected,
    ulong CommandsDropped,
    ulong CallbackOverruns,
    ulong StreamStarvations,
    ulong StreamUnderrunFrames,
    ulong ReclaimOverflow);

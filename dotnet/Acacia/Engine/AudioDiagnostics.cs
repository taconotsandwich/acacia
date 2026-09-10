namespace Acacia.Engine;

public readonly record struct AudioDiagnostics(
    ulong VoicesRejected,
    ulong ScheduledRejected,
    ulong CommandsDropped,
    ulong CallbackDeadlineMisses,
    ulong OutputStarvations,
    ulong OutputUnderrunFrames,
    ulong StreamStarvations,
    ulong StreamUnderrunFrames,
    ulong ReclaimOverflow);

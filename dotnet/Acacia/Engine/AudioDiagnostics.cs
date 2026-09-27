namespace Acacia.Engine;

public readonly record struct AudioDiagnostics(
    ulong VoicesRejected,
    ulong ScheduledRejected,
    ulong CommandsDropped,
    ulong CallbackDeadlineMisses,
    ulong RenderAvgMicros,
    ulong RenderMaxMicros,
    ulong OutputStarvations,
    ulong OutputUnderrunFrames,
    ulong StreamStarvations,
    ulong StreamUnderrunFrames,
    ulong ReclaimOverflow,
    double RenderAvgPercent,
    double RenderMaxPercent,
    ulong StreamAvgMicros,
    ulong StreamMaxMicros);

public readonly record struct AudioCpuCost(ulong AvgMicros, ulong MaxMicros);

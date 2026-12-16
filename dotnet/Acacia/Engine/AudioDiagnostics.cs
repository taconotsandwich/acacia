namespace Acacia.Engine;

internal readonly record struct AudioDiagnostics(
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
    ulong StreamMaxMicros,
    ulong StreamProcessingAvgMicros,
    ulong StreamProcessingMaxMicros,
    ulong StreamIoAvgMicros,
    ulong StreamIoMaxMicros,
    ulong StreamIoCalls,
    ulong StreamIoBytes,
    ulong RenderWindow,
    ulong RenderMeasurements,
    ulong StreamWindow,
    ulong StreamMeasurements
);

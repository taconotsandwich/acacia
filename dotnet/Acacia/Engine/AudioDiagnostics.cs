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
    ulong StreamMeasurements);

public readonly record struct AudioCpuCost(
    ulong AvgMicros, ulong MaxMicros, ulong Window, ulong Measurements);

/// <summary>Bus processing cost; inclusive cost adds upstream voices, buses and sidechains, counting each shared dependency once.</summary>
public readonly record struct AudioBusCpuCost(AudioCpuCost Exclusive, AudioCpuCost Inclusive);

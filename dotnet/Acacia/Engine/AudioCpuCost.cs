namespace Acacia.Engine;

public readonly record struct AudioCpuCost(
    ulong AvgMicros, ulong MaxMicros, ulong Window, ulong Measurements);

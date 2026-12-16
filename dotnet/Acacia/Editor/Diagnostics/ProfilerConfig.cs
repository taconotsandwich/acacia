namespace Acacia.Editor.Diagnostics;

public sealed record ProfilerConfig(
    bool Enabled,
    ProfilerDetailLevel DetailLevel,
    bool GpuProfiling,
    int RingBufferCapacity
);

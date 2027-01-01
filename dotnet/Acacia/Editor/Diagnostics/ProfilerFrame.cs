namespace Acacia.Editor.Diagnostics;

public sealed record ProfilerFrame(
    ulong FrameNumber,
    double TotalUs,
    int DroppedSpans,
    PhaseTimings Phases,
    IReadOnlyList<SystemTiming> Systems,
    IReadOnlyList<SpanRecord> Spans,
    IReadOnlyList<CounterRecord> Counters,
    IReadOnlyList<GaugeRecord> Gauges,
    IReadOnlyList<GpuPassTiming> GpuPasses
);

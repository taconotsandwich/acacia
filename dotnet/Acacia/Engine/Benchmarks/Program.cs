using Acacia.Engine;
using BenchmarkDotNet.Attributes;
using BenchmarkDotNet.Running;

BenchmarkRunner.Run<FfiBoundaryBenchmarks>();

[MemoryDiagnoser]
public class FfiBoundaryBenchmarks
{
    private const int PhaseScriptCount = 4_096;
    private readonly Entity _entity = new() { Bits = 0x0000000100001000UL };
    private readonly FfiTransform3D _transform = new()
    {
        Position = new Vec3 { X = 1f, Y = 2f, Z = 3f },
        Rotation = new Quat { X = 0f, Y = 0f, Z = 0f, W = 1f },
        Scale = new Vec3 { X = 1f, Y = 1f, Z = 1f },
    };

    [GlobalSetup]
    public void Setup()
    {
        Profiler.FfiMetricsEnabled = false;
        Profiler.ResetFfiMetrics();
        TransformFrameCache.Discard();
    }

    [Benchmark(Baseline = true)]
    public bool DisabledProfilerGuard()
    {
        if (!FfiCallProfiler.Enabled)
            return false;

        FfiCallProfiler.Record("Transform", FfiCallMode.SnapshotRead, "guard", FfiCallProfiler.GetTimestamp());
        return true;
    }

    [Benchmark]
    public IReadOnlyList<FfiCallMetric> EnabledProfilerRecordAndCapture()
    {
        Profiler.FfiMetricsEnabled = true;
        long start = FfiCallProfiler.GetTimestamp();
        FfiCallProfiler.Record("Transform", FfiCallMode.SnapshotRead, "bench_call", start);
        return Profiler.CaptureFfiMetrics(reset: true);
    }

    [Benchmark]
    public bool TransformFrameCacheQueueAndRead()
    {
        TransformFrameCache.Begin();
        try
        {
            TransformFrameCache.TryQueueLocal3D(_entity, _transform);
            return TransformFrameCache.TryReadLocal3D(_entity, out _);
        }
        finally
        {
            TransformFrameCache.Discard();
        }
    }

    [Benchmark]
    public int TransformPhaseCoalescesCallbacks()
    {
        TransformFrameCache.BeginPhase();
        try
        {
            for (int index = 0; index < PhaseScriptCount; index++)
            {
                TransformFrameCache.Begin();
                var transform = _transform;
                transform.Position.X = index;
                TransformFrameCache.TryQueueLocal3D(_entity, transform);
                TransformFrameCache.End();
            }
            return TransformFrameCache.PendingPhaseLocal3DWriteCountForTests;
        }
        finally
        {
            TransformFrameCache.Discard();
        }
    }
}

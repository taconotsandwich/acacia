using Acacia.Engine;
using BenchmarkDotNet.Attributes;

namespace Acacia.Engine.Benchmarks;

[MemoryDiagnoser]
public class FfiBoundaryBenchmarks
{
    private const int PhaseScriptCount = 4_096;
    private bool _disabledResult;
    private Entity _entity;
    private string _profileCategory = null!;
    private FfiTransform3D _transform = new()
    {
        Position = new Vec3
        {
            X = 1f,
            Y = 2f,
            Z = 3f,
        },
        Rotation = new Quat
        {
            X = 0f,
            Y = 0f,
            Z = 0f,
            W = 1f,
        },
        Scale = new Vec3
        {
            X = 1f,
            Y = 1f,
            Z = 1f,
        },
    };

    [GlobalSetup]
    public void Setup()
    {
        BenchmarkFixture sample = BenchmarkSamples.Require("sample-core");
        ulong sampleSeed = sample.WorkloadSeed("sample-core");
        _disabledResult = (sampleSeed & 1UL) != 0;
        _profileCategory = sample.WorkloadTag("sample-core");
        _entity = new Entity { Bits = 0x0000000100001000UL + (sampleSeed & 0x0fffUL) };
        _transform.Position.X = 1f + (sampleSeed & 0xffUL) / 256f;
        FfiCallProfiler.SetEnabled(false);
        FfiCallProfiler.Reset();
        TransformFrameCache.Discard();
    }

    [Benchmark(Description = "scripting-cs.profiler.disabled-guard", Baseline = true)]
    public bool DisabledProfilerGuard()
    {
        if (!FfiCallProfiler.Enabled)
            return _disabledResult;

        FfiCallProfiler.Record(_profileCategory, FfiCallMode.SnapshotRead, "guard", FfiCallProfiler.GetTimestamp());
        return true;
    }

    [Benchmark(Description = "scripting-cs.profiler.record-and-capture")]
    public int EnabledProfilerRecordAndCapture()
    {
        FfiCallProfiler.SetEnabled(true);
        long start = FfiCallProfiler.GetTimestamp();
        FfiCallProfiler.Record(_profileCategory, FfiCallMode.SnapshotRead, "bench_call", start);
        return FfiCallProfiler.Capture(reset: true).Count;
    }

    [Benchmark(Description = "scripting-cs.transform-cache.queue-and-read")]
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

    [Benchmark(Description = "scripting-cs.transform-phase.coalesce-4096")]
    public int TransformPhaseCoalescesCallbacks()
    {
        TransformFrameCache.BeginPhase();
        try
        {
            for (int index = 0; index < PhaseScriptCount; index++)
            {
                TransformFrameCache.Begin();
                var transform = _transform;
                transform.Position.X += index;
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

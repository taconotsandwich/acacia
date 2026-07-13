using Acacia.Engine;
using BenchmarkDotNet.Attributes;
using BenchmarkDotNet.Running;

BenchmarkSwitcher.FromAssembly(typeof(FfiBoundaryBenchmarks).Assembly).Run(args);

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

[MemoryDiagnoser]
public class ManagedScriptDispatchBenchmarks
{
    private byte[] _request = null!;
    private byte[] _packet = null!;
    private ulong[] _handles = null!;

    [Params(1_024, 8_192)]
    public int ScriptCount { get; set; }

    [GlobalSetup]
    public void Setup()
    {
        ScriptOwnerCache.EvictAll();
        _handles = new ulong[ScriptCount];
        int entriesOffset = ScriptPacketWire.Align8(
            ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchPhaseSize);
        int usedBytes = checked(
            entriesOffset + ScriptCount * ScriptPacketWire.DispatchPhaseEntrySize);
        _request = new byte[usedBytes];
        _packet = new byte[usedBytes];
        ScriptPacketWire.WriteHeader(
            _request,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchPhase,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)usedBytes),
                0,
                1,
                ScriptPacketWire.HeaderSize,
                checked((uint)entriesOffset),
                checked((uint)(ScriptCount * ScriptPacketWire.DispatchPhaseEntrySize)),
                1,
                0,
                1));
        ScriptPacketWire.WriteDispatchPhase(
            _request.AsSpan(ScriptPacketWire.HeaderSize),
            new ScriptDispatchPhaseRecord(
                ScriptDispatchPhase.Update,
                checked((uint)entriesOffset),
                checked((uint)ScriptCount),
                1,
                1f / 60f));
        for (int index = 0; index < ScriptCount; index++)
        {
            ulong handle = MarshalHelper.Alloc(new ManagedUpdateBenchmarkScript());
            _handles[index] = handle;
            ScriptPacketWire.WriteDispatchPhaseEntry(
                _request.AsSpan(
                    entriesOffset + index * ScriptPacketWire.DispatchPhaseEntrySize,
                    ScriptPacketWire.DispatchPhaseEntrySize),
                new ScriptDispatchPhaseEntry(
                    handle,
                    checked(0x0000000100000001UL + (ulong)index),
                    1,
                    ScriptDispatchEntryFlags.Invoke));
        }
    }

    [GlobalCleanup]
    public void Cleanup()
    {
        foreach (ulong handle in _handles)
            MarshalHelper.Free(handle);
        ScriptOwnerCache.EvictAll();
    }

    [Benchmark]
    public unsafe uint DispatchManagedUpdate()
    {
        _request.CopyTo(_packet, 0);
        fixed (byte* packet = _packet)
            return ScriptBridge.InvokeDispatchPacket((nint)packet, checked((uint)_packet.Length));
    }

    private sealed class ManagedUpdateBenchmarkScript : AcaciaScript, IUpdate
    {
        private int _updates;

        public void Update() => _updates++;
    }
}

using System.Diagnostics;
using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;
using Xunit.Abstractions;

namespace Acacia.Engine.Tests;

public sealed class TweenAllocationTests(ITestOutputHelper output)
{
    [Fact]
    public void ReplayingPreparedDefinitionsAvoidsRepeatedGraphEncodingAllocations()
    {
        if (!NativeFfiFixture.IsAvailable("prepared tween allocations", "acacia_tween_definition_play", "acacia_test_world_install")) return;
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var clip = TweenClip.Sequence();
            for (int i = 0; i < 64; i++)
                clip = clip.Append(TweenClip.To(TweenTarget<Vector3>.Named("position"), Vector3.One * i, 1))
                    .Append(TweenClip.Callback("marker"));
            var bindings = new TweenBindings().BindTarget("position", TweenTargets.LocalPosition3D(entity))
                .BindCallback("marker", () => {});
            for (int i = 0; i < 16; i++) Retire(clip.Play(bindings));
            (long bytes, double ns) Measure(bool fresh)
            {
                long bytes = 0, ticks = 0;
                for (int i = 0; i < 64; i++)
                {
                    var candidate = fresh ? clip.With(clip.Settings) : clip;
                    long before = GC.GetAllocatedBytesForCurrentThread();
                    long start = Stopwatch.GetTimestamp();
                    var handle = candidate.Play(bindings);
                    ticks += Stopwatch.GetTimestamp() - start;
                    bytes += GC.GetAllocatedBytesForCurrentThread() - before;
                    Retire(handle);
                }
                return (bytes / 64, ticks * 1e9 / Stopwatch.Frequency / 64);
            }
            var cold = Measure(true);
            var warm = Measure(false);
            output.WriteLine($"129-node Play: unprepared={cold.bytes} managed bytes/{cold.ns:F1} ns; prepared={warm.bytes} managed bytes/{warm.ns:F1} ns. Playback still allocates.");
            Assert.True(warm.bytes < cold.bytes, $"Prepared={warm.bytes}; unprepared={cold.bytes}");
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        }
        finally { TweenPlugin.Reset(); Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world)); }
    }

    private static void Retire(TweenHandle handle)
    {
        handle.Kill();
        TweenPlugin.DrainCompletions();
    }

    [Fact]
    public void RunningClipTicksAndRetainedSnapshotsCreateNoManagedGarbage()
    {
        if (!NativeFfiFixture.IsAvailable("tween allocations", "acacia_tween_clip_play", "acacia_test_world_install")) return;
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var handle = TweenClip.To(TweenTargets.LocalPosition3D(entity), Vector3.One, 10000)
                .Append(TweenClip.Delay(1)).With(new() { Clock = TweenClock.Manual }).Play();
            for (int i = 0; i < 256; i++) { TweenPlugin.Advance(0.001); _ = handle.GetSnapshot(); }
            long before = GC.GetAllocatedBytesForCurrentThread();
            long start = Stopwatch.GetTimestamp();
            for (int i = 0; i < 1000; i++) TweenPlugin.Advance(0.001);
            double advanceNs = Stopwatch.GetElapsedTime(start).TotalNanoseconds / 1000;
            long advancementBytes = GC.GetAllocatedBytesForCurrentThread() - before;
            before = GC.GetAllocatedBytesForCurrentThread();
            start = Stopwatch.GetTimestamp();
            double elapsed = 0;
            for (int i = 0; i < 10000; i++) elapsed += handle.GetSnapshot()!.Value.Elapsed;
            double snapshotNs = Stopwatch.GetElapsedTime(start).TotalNanoseconds / 10000;
            long snapshotBytes = GC.GetAllocatedBytesForCurrentThread() - before;
            Assert.True(elapsed > 0);
            output.WriteLine($"Managed bridge: advance={advanceNs:F1} ns/call, snapshot={snapshotNs:F1} ns/call; allocated bytes={advancementBytes}/{snapshotBytes}");
            Assert.Equal(0, advancementBytes);
            Assert.Equal(0, snapshotBytes);
        }
        finally { TweenPlugin.Reset(); Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world)); }
    }
}

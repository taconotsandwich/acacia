using System.Diagnostics;
using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;
using Xunit.Abstractions;

namespace Acacia.Engine.Tests;

public sealed class TweenAllocationTests(ITestOutputHelper output)
{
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

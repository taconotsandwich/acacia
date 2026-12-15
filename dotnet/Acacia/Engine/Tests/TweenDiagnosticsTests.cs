using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenDiagnosticsTests
{
    [Fact]
    public void ScheduledDiagnosticsCopyFixedDomainOrderWithoutAllocating()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "scheduled tween diagnostics",
                "acacia_tween_copy_scheduled_diagnostics",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var values = new TweenAdvanceDiagnostic[9];
            Assert.Equal(0, TweenPlugin.CopyScheduledDiagnostics([]));
            Assert.Equal(3, TweenPlugin.CopyScheduledDiagnostics(values.AsSpan(0, 3)));
            for (int i = 0; i < 128; i++)
                TweenPlugin.CopyScheduledDiagnostics(values);
            long before = GC.GetAllocatedBytesForCurrentThread();
            int count = TweenPlugin.CopyScheduledDiagnostics(values);
            Assert.Equal(0, GC.GetAllocatedBytesForCurrentThread() - before);
            Assert.Equal(8, count);
            for (int i = 0; i < count; i++)
                Assert.Equal(
                    new TweenAdvanceDiagnostic(
                        i % 2 == 0 ? TweenClock.Game : TweenClock.Real,
                        (TweenUpdatePhase)(i / 2),
                        null,
                        0,
                        0
                    ),
                    values[i]
                );
            Assert.Equal(default, values[8]);
            TweenPlugin.Initialize();
            TweenPlugin.Reset();
            Assert.Equal(8, TweenPlugin.CopyScheduledDiagnostics(values));
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void ManualAdvanceUpdatesEveryManualPhaseAndDefersUserCode()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "manual tween advancement",
                "acacia_tween_advance_manual",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            int calls = 0;
            var scaled = TweenClip.Delay(1).Play();
            var handles = Enum.GetValues<TweenUpdatePhase>()
                .Select(phase =>
                    TweenClip
                        .Delay(1)
                        .Append(TweenClip.Callback(() => calls++))
                        .With(new() { Clock = TweenClock.Manual, UpdatePhase = phase })
                        .Play()
                )
                .ToArray();
            Assert.Throws<TweenException>(() => TweenPlugin.AdvanceManual(double.NaN));
            Assert.All(handles, handle => Assert.Equal(0, handle.GetSnapshot()!.Value.Elapsed));
            TweenPlugin.AdvanceManual(1);
            Assert.All(handles, handle => Assert.False(handle.IsActive));
            Assert.Equal(0, scaled.GetSnapshot()!.Value.Elapsed);
            Assert.Equal(0, calls);
            TweenPlugin.DrainCompletions();
            Assert.Equal(4, calls);
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void SnapshotTracksPendingDelayPauseAndReverseLegs()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "tween diagnostics",
                "acacia_tween_copy_snapshots",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            foreach (var repeat in new[] { TweenRepeat.Yoyo(2), TweenRepeat.Rewind(2) })
            {
                var handle = TweenClip
                    .Delay(1)
                    .With(
                        new()
                        {
                            Delay = 0.5,
                            Repeat = repeat,
                            Clock = TweenClock.Manual,
                        }
                    )
                    .Play();
                Assert.Equal(TweenPlaybackState.Pending, handle.GetSnapshot()!.Value.State);
                handle.Pause();
                TweenPlugin.Advance(10);
                Assert.Equal(TweenPlaybackState.Paused, handle.GetSnapshot()!.Value.State);
                Assert.Equal(0, handle.GetSnapshot()!.Value.Elapsed);
                handle.Resume();
                Assert.Equal(TweenPlaybackState.Pending, handle.GetSnapshot()!.Value.State);
                TweenPlugin.Advance(0.25);
                Assert.Equal(TweenPlaybackState.Delayed, handle.GetSnapshot()!.Value.State);
                Assert.Equal(0, handle.GetSnapshot()!.Value.CycleProgress);
                TweenPlugin.Advance(1.5);
                var snapshot = handle.GetSnapshot()!.Value;
                Assert.Equal(TweenPlaybackState.Playing, snapshot.State);
                Assert.Equal(0.25, snapshot.CycleProgress);
                Assert.Equal(1ul, snapshot.CompletedCycles);
                Assert.True(snapshot.IsReversing);
                Assert.Equal(1.75 / 4.5, snapshot.TotalProgress);
                handle.Seek(4.5);
                Assert.True(handle.IsActive);
                snapshot = handle.GetSnapshot()!.Value;
                Assert.Equal(1, snapshot.CycleProgress);
                Assert.Equal(4ul, snapshot.CompletedCycles);
                Assert.True(snapshot.IsReversing);
                TweenPlugin.Advance(0);
                Assert.False(handle.IsActive);
            }
            var infinite = TweenClip
                .Delay(1)
                .With(new() { Repeat = TweenRepeat.Forever(TweenCycleMode.Yoyo), Clock = TweenClock.Manual })
                .Play();
            TweenPlugin.Advance(3.5);
            Assert.Null(infinite.GetSnapshot()!.Value.TotalProgress);
            Assert.Equal(0.5, infinite.GetSnapshot()!.Value.CycleProgress);
            Assert.True(infinite.GetSnapshot()!.Value.IsReversing);
            var zero = TweenClip.Delay(0).Play();
            zero.Pause();
            Assert.Equal(0ul, zero.GetSnapshot()!.Value.CompletedCycles);
            Assert.Equal(0, zero.GetSnapshot()!.Value.TotalProgress);
            var zeroWait = zero.WaitAsync(TestContext.Current.CancellationToken);
            zero.Complete();
            Assert.Equal(1ul, zeroWait.Settled().CompletedCycles);
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void CopySnapshotsIncludesEveryLiveRootAcrossBatchesWithoutAllocating()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "tween diagnostics",
                "acacia_tween_copy_snapshots",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var handles = new TweenHandle[130];
            for (int i = 0; i < handles.Length; i++)
                handles[i] = TweenClip.Delay(1).Append(TweenClip.Delay(1)).Play();
            var snapshots = new TweenSnapshot[135];
            Assert.Equal(0, TweenPlugin.CopySnapshots([]));
            Assert.Equal(1, TweenPlugin.CopySnapshots(snapshots.AsSpan(0, 1)));
            for (int i = 0; i < 256; i++)
                TweenPlugin.CopySnapshots(snapshots);
            long before = GC.GetAllocatedBytesForCurrentThread();
            int count = TweenPlugin.CopySnapshots(snapshots);
            long allocated = GC.GetAllocatedBytesForCurrentThread() - before;
            Assert.Equal(0, allocated);
            Assert.Equal(130, count);
            Assert.Equal(
                handles.Select(h => h.Id).OrderBy(id => id.ToString()),
                snapshots.Take(count).Select(s => s.Id).OrderBy(id => id.ToString())
            );
            Assert.Equal(default, snapshots[130]);
            handles[0].Kill();
            Assert.Equal(129, TweenPlugin.CopySnapshots(snapshots));
            Assert.DoesNotContain(snapshots.Take(129), s => s.Id == handles[0].Id);
            TweenPlugin.Reset();
            Assert.Equal(0, TweenPlugin.CopySnapshots(snapshots));
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}

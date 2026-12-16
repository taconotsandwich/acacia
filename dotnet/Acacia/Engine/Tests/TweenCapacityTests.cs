using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenCapacityTests
{
    private static readonly TweenCapacity Capacity = new(2, 2, 16, 4, 16);
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    [Fact]
    public void InitializationRequiresTheSameConfigurationAndPreservesCallbacks()
    {
        WithWorld(Capacity, () =>
        {
            int calls = 0;
            var handle = TweenClip.Delay(1).Play().OnComplete(() => calls++);
            TweenPlugin.Initialize(Capacity);
            Assert.Throws<TweenException>(() => TweenPlugin.Initialize(Capacity with { Callbacks = 5 }));
            handle.Complete();
            var report = TweenPlugin.DrainCallbacks();
            Assert.Equal(1, calls);
            Assert.Equal(1u, report.Released);
            Assert.Equal(default, TweenPlugin.GetStatistics());
        });
    }

    [Fact]
    public void IndividualRootsSequenceRootsAndCompiledNodesHaveIndependentLimits()
    {
        WithWorld(Capacity with { Tweens = 1, Sequences = 1, TimelineNodes = 4 }, () =>
        {
            var root = TweenClip.Delay(1).Play();
            Assert.Throws<TweenException>(() => TweenClip.Delay(1).Play());
            var large = TweenClip
                .Sequence()
                .Append(TweenClip.Delay(1))
                .Append(TweenClip.Delay(1))
                .Append(TweenClip.Delay(1));
            Assert.Throws<TweenException>(() => large.Play());
            var sequence = TweenClip.Sequence().Append(TweenClip.Callback(() => { })).Play();
            Assert.Equal(new TweenStatistics(1, 1, 1, 0), TweenPlugin.GetStatistics());
            root.Kill();
            sequence.Kill();
            Assert.Equal(1u, TweenPlugin.GetStatistics().PendingNotifications);
            TweenPlugin.DrainCallbacks();
            Assert.Equal(default, TweenPlugin.GetStatistics());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            large.Play();
        });
    }

    [Fact]
    public void HandlerReplacementWorksAtFullCapacityAndEveryTerminationReleasesIt()
    {
        WithWorld(Capacity with { Callbacks = 1 }, () =>
        {
            int calls = 0;
            for (int i = 0; i < 2048; i++)
            {
                var handle = TweenClip.Delay(1).Play().OnComplete(() => throw new Exception("old handler"));
                handle.OnComplete(() => calls++);
                Assert.Throws<TweenException>(() => handle.OnTerminated(_ => { }));
                Assert.Equal(1u, TweenPlugin.GetStatistics().ReservedCallbacks);
                if (i % 2 == 0)
                    handle.Complete();
                else
                    handle.Kill();
                Assert.Equal(1u, TweenPlugin.GetStatistics().ReservedCallbacks);
                var report = TweenPlugin.DrainCallbacks();
                Assert.Equal(1u, report.Released);
                Assert.Empty(report.Failures);
                Assert.Equal(default, TweenPlugin.GetStatistics());
                Assert.Equal(0, TweenCallbackRegistry.LiveCount);
                handle.OnComplete(() => throw new Exception("late handler"));
                Assert.Equal(0u, TweenPlugin.GetStatistics().ReservedCallbacks);
            }
            Assert.Equal(1024, calls);
        });
    }

    [Fact]
    public void OverflowLeavesTimeUnchangedAndReservedCleanupFitsTheFullQueue()
    {
        WithWorld(Capacity with { PendingNotifications = 5 }, () =>
        {
            int calls = 0;
            var handle = TweenClip
                .Delay(1)
                .Append(TweenClip.Callback(() => calls++))
                .With(Manual with { Repeat = TweenRepeat.Restart(10) })
                .Play();
            var before = handle.GetSnapshot();
            Assert.Throws<TweenException>(() => TweenPlugin.AdvanceManual(10));
            Assert.Equal(before, handle.GetSnapshot());
            Assert.Equal(0u, TweenPlugin.GetStatistics().PendingNotifications);
            TweenPlugin.AdvanceManual(3);
            Assert.Equal(3u, TweenPlugin.GetStatistics().PendingNotifications);
            var atThree = handle.GetSnapshot();
            Assert.Throws<TweenException>(() => TweenPlugin.AdvanceManual(1));
            Assert.Equal(atThree, handle.GetSnapshot());
            handle.Kill();
            Assert.Equal(4u, TweenPlugin.GetStatistics().PendingNotifications);
            var report = TweenPlugin.DrainCallbacks();
            Assert.Equal(3, calls);
            Assert.Equal(3u, report.Invoked);
            Assert.Equal(1u, report.Released);
            Assert.Equal(default, TweenPlugin.GetStatistics());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void HugeInstantaneousRepetitionFailsPromptlyAndCanStillReset()
    {
        WithWorld(Capacity, () =>
        {
            var handle = TweenClip
                .Callback(() => throw new Exception("overflow callback"))
                .With(Manual with { Repeat = TweenRepeat.Restart(1_000_000_000) })
                .Play();
            var handleWait = handle.WaitAsync(TestContext.Current.CancellationToken);
            var before = handle.GetSnapshot();
            Assert.Throws<TweenException>(() => TweenPlugin.AdvanceManual(0));
            Assert.Throws<TweenException>(handle.Complete);
            Assert.Equal(before, handle.GetSnapshot());
            Assert.Equal(1u, TweenPlugin.Reset().Released);
            Assert.Equal(TweenOutcome.SessionReset, handleWait.Outcome());
            Assert.Equal(default, TweenPlugin.GetStatistics());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void AllManualPhasesAreCheckedBeforeAnyPhaseAdvances()
    {
        WithWorld(Capacity with { PendingNotifications = 6 }, () =>
        {
            var early = TweenClip.Delay(10).With(Manual with { UpdatePhase = TweenUpdatePhase.EarlyUpdate }).Play();
            var late = TweenClip
                .Callback(() => { })
                .With(Manual with { UpdatePhase = TweenUpdatePhase.LateUpdate, Repeat = TweenRepeat.Restart(4) })
                .Play();
            Assert.Throws<TweenException>(() => TweenPlugin.AdvanceManual(1));
            Assert.Equal(0, early.GetSnapshot()!.Value.Elapsed);
            Assert.True(late.IsActive);
        });
    }

    [Fact]
    public void FailedForcedCompletionRestoresInfinitePlaybackSettings()
    {
        WithWorld(Capacity with { PendingNotifications = 5 }, () =>
        {
            var clip = TweenClip.Sequence();
            foreach (double at in new[] { 0.25, 0.5, 0.75, 1 })
                clip = clip.Insert(at, TweenClip.Callback(() => { }));
            var handle = clip.With(Manual with { Repeat = TweenRepeat.Forever(TweenCycleMode.Restart) }).Play();
            var before = handle.GetSnapshot();
            Assert.Throws<TweenException>(handle.Complete);
            Assert.Equal(before, handle.GetSnapshot());
            TweenPlugin.AdvanceManual(0.125);
            Assert.True(double.IsPositiveInfinity(handle.GetSnapshot()!.Value.Duration));
            handle.Kill();
            Assert.Equal(4u, TweenPlugin.GetStatistics().PendingNotifications);
            TweenPlugin.DrainCallbacks();
            Assert.Equal(default, TweenPlugin.GetStatistics());
        });
    }

    [Fact]
    public void OverflowPreservesRealComponentValuesAndCanRetryAfterCleanup()
    {
        WithWorld(Capacity with { PendingNotifications = 5 }, () =>
        {
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var transform = new Transform3D(entity);
            var handle = TweenClip
                .To(TweenTargets.LocalPosition3D(entity), System.Numerics.Vector3.UnitX * 10, 1, Manual)
                .Play();
            var burst = TweenClip.Callback(() => { }).With(Manual with { Repeat = TweenRepeat.Restart(3) }).Play();
            Assert.Throws<TweenException>(() => TweenPlugin.AdvanceManual(1));
            Assert.Equal(System.Numerics.Vector3.Zero, transform.LocalPosition);
            Assert.Equal(0, handle.GetSnapshot()!.Value.Elapsed);
            burst.Kill();
            TweenPlugin.DrainCallbacks();
            TweenPlugin.AdvanceManual(1);
            Assert.Equal(System.Numerics.Vector3.UnitX * 10, transform.LocalPosition);
        });
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void RejectedAdvanceDeliversCleanupBeforeReportingEveryFailure(bool throwingObserver)
    {
        WithWorld(Capacity with { PendingNotifications = 8 }, () =>
        {
            var blocker = TweenClip
                .Delay(0.125)
                .Append(TweenClip.Callback(() => throw new Exception("marker ran")))
                .With(Manual with { Repeat = TweenRepeat.Restart(16) })
                .Play();
            int baseline = TweenCallbackRegistry.LiveCount;
            int delivered = 0;
            var callbackError = new InvalidOperationException("cleanup observer failed");
            var canceled = TweenClip
                .Delay(1)
                .With(Manual)
                .Play()
                .OnTerminated(result =>
                {
                    Assert.Equal(TweenOutcome.Canceled, result.Outcome);
                    delivered++;
                    // Overwrite the native thread-local error during dispatch.
                    NativeMethods.acacia_tween_advance(-1, TweenClock.Manual.NativeKind, (byte)TweenUpdatePhase.Update);
                    if (throwingObserver)
                        throw callbackError;
                });
            canceled.Pause();
            using var cancellation = new CancellationTokenSource();
            var wait = canceled.WaitAsync(cancellation.Token);
            cancellation.Cancel();
            var before = blocker.GetSnapshot();
            var error = Record.Exception(() => TweenPlugin.Advance(2));
            if (throwingObserver)
            {
                var aggregate = Assert.IsType<AggregateException>(error);
                Assert.Equal(2, aggregate.InnerExceptions.Count);
                Assert.Equal(
                    TweenError.CapacityExceeded,
                    Assert.IsType<TweenException>(aggregate.InnerExceptions[0]).Error
                );
                Assert.Same(callbackError, aggregate.InnerExceptions[1]);
            }
            else
                Assert.Equal(TweenError.CapacityExceeded, Assert.IsType<TweenException>(error).Error);
            Assert.True(wait.IsCompletedSuccessfully);
            Assert.Equal(TweenOutcome.Canceled, wait.Outcome());
            Assert.Equal(1, delivered);
            Assert.Equal(before, blocker.GetSnapshot());
            Assert.Equal(baseline, TweenCallbackRegistry.LiveCount);
            Assert.Equal(0u, TweenPlugin.GetStatistics().PendingNotifications);
            Assert.Equal(
                TweenError.CapacityExceeded,
                Assert.Throws<TweenException>(() => TweenPlugin.Advance(2)).Error
            );
            Assert.Equal(1, delivered);
        });
    }

    private static void WithWorld(TweenCapacity capacity, Action action)
    {
        if (
            !NativeFfiFixture.IsAvailable("tween capacities", "acacia_tween_init_capacity", "acacia_test_world_install")
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            TweenPlugin.Initialize(capacity);
            action();
        }
        finally
        {
            TweenPlugin.Reset();
            TweenCallbackRegistry.Clear();
            NativeTestFixtures.acacia_test_world_uninstall(world);
        }
    }
}

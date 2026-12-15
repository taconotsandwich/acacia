using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenDispatchReportTests
{
    [Fact]
    public void ReportCountsAllHandlersAndRetainsFailureIdentityAfterBatchCleanup()
    {
        WithWorld(() =>
        {
            int calls = 0;
            var ids = new List<TweenId>();
            for (int i = 0; i < 64; i++)
            {
                int index = i;
                var handle = TweenClip
                    .Delay(1)
                    .Append(
                        TweenClip.Callback(() =>
                        {
                            calls++;
                            if (index == 0)
                                throw new InvalidOperationException("first marker");
                        })
                    )
                    .With(new() { Clock = TweenClock.Manual })
                    .Play();
                ids.Add(handle.Id);
                handle.OnComplete(() =>
                {
                    calls++;
                    if (index == 0)
                        throw new InvalidOperationException("first completion");
                });
                handle.OnTerminated(_ => calls++);
            }
            TweenPlugin.AdvanceManual(1);
            var report = TweenPlugin.DrainCallbacks();
            Assert.Equal(192, calls);
            Assert.Equal(192u, report.Invoked);
            Assert.Equal(192u, report.Released);
            Assert.Equal(new[] { "first marker", "first completion" }, report.Failures.Select(f => f.Message));
            Assert.All(report.Failures, failure => Assert.Equal(ids[0], failure.Playback));
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            Assert.Equal(0u, TweenPlugin.DrainCallbacks().Invoked);
        });
    }

    [Fact]
    public void RepeatsCountAttemptsSeparatelyFromReleasesAndKillSuppressesCompletion()
    {
        WithWorld(() =>
        {
            foreach (bool kill in new[] { false, true })
            {
                var handle = TweenClip
                    .Delay(0.25)
                    .Append(TweenClip.Callback(() => { }))
                    .With(new() { Repeat = TweenRepeat.Restart(3) })
                    .Play();
                handle.OnComplete(() => { }).OnTerminated(_ => { });
                if (kill)
                    handle.Kill();
                else
                    handle.Complete();
                var report = TweenPlugin.DrainCallbacks();
                Assert.Equal(kill ? 1u : 5u, report.Invoked);
                Assert.Equal(3u, report.Released);
                Assert.Empty(report.Failures);
            }
        });
    }

    [Fact]
    public void NestedDrainDefersReentrantWorkToTheNextEpoch()
    {
        WithWorld(() =>
        {
            int calls = 0;
            TweenClip
                .Callback(() =>
                {
                    TweenClip.Callback(() => calls++).Play().Complete();
                    Assert.Equal(0u, TweenPlugin.DrainCallbacks().Invoked);
                    TweenPlugin.DrainCompletions();
                })
                .Play()
                .Complete();
            var report = TweenPlugin.DrainCallbacks();
            Assert.Equal(1u, report.Invoked);
            Assert.Equal(1u, report.Released);
            Assert.Equal(0, calls);
            report = TweenPlugin.DrainCallbacks();
            Assert.Equal(1u, report.Invoked);
            Assert.Equal(1u, report.Released);
            Assert.Equal(1, calls);
        });
    }

    [Fact]
    public void SuccessfulReportsDoNotAllocateManagedStorage()
    {
        WithWorld(() =>
        {
            for (int i = 0; i < 64; i++)
                TweenClip.Callback(() => { }).Play().OnComplete(() => { }).OnTerminated(_ => { }).Complete();
            TweenPlugin.DrainCallbacks();
            for (int i = 0; i < 64; i++)
                TweenClip.Callback(() => { }).Play().OnComplete(() => { }).OnTerminated(_ => { }).Complete();
            long before = GC.GetAllocatedBytesForCurrentThread();
            var report = TweenPlugin.DrainCallbacks();
            long allocated = GC.GetAllocatedBytesForCurrentThread() - before;
            Assert.Equal(0, allocated);
            Assert.Equal(192u, report.Invoked);
            Assert.Equal(192u, report.Released);
        });
    }

    private static void WithWorld(Action action)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "tween dispatch reports",
                "acacia_tween_drain_callbacks",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action();
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}

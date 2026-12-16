using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenResetReportTests
{
    [Fact]
    public void ResetReportsCleanupAndHoldsCreationGuardThroughTerminationCallbacks()
    {
        WithWorld(() =>
        {
            int calls = 0;
            var handles = new List<TweenHandle>();
            var waits = new List<ValueTask<TweenResult?>>();
            for (int i = 0; i < 3; i++)
            {
                int index = i;
                var handle = TweenClip
                    .Delay(1)
                    .Append(TweenClip.Callback(() => throw new Exception("suppressed marker")))
                    .Play();
                waits.Add(handle.WaitAsync(TestContext.Current.CancellationToken));
                handle.OnComplete(() => throw new Exception("suppressed completion"));
                handle.OnTerminated(result =>
                {
                    calls++;
                    Assert.Equal(index == 0 ? TweenOutcome.Completed : TweenOutcome.SessionReset, result.Outcome);
                    Assert.Throws<TweenException>(() => TweenClip.Delay(1).Play());
                    Assert.Throws<TweenException>(() => TweenPreview.Begin(TweenClip.Delay(1)));
                    Assert.Equal(0u, TweenPlugin.Reset().Invoked);
                    if (index == 0)
                        throw new Exception("termination failed");
                });
                if (index == 0)
                    handle.Complete();
                if (index == 1)
                    handle.Pause();
                handles.Add(handle);
            }
            var report = TweenPlugin.Reset();
            Assert.Equal(3u, report.Invoked);
            Assert.Equal(9u, report.Released);
            Assert.Equal(handles[0].Id, Assert.Single(report.Failures).Playback);
            Assert.Equal("termination failed", report.Failures[0].Message);
            Assert.Equal(3, calls);
            Assert.All(handles, handle => Assert.False(handle.IsActive));
            Assert.All(waits, wait => Assert.True(wait.IsCompletedSuccessfully));
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            Assert.Equal(0u, TweenPlugin.DrainCallbacks().Invoked);
            Assert.True(TweenClip.Delay(1).Play().IsActive);
        });
    }

    [Fact]
    public void ResetInsideDrainedBatchSettlesEveryOldWaiterAndDefersFreshCallbacks()
    {
        WithWorld(() =>
        {
            int freshCalls = 0,
                terminations = 0;
            TweenDispatchReport reset = default;
            var waits = new List<ValueTask<TweenResult?>>();
            for (int i = 0; i < 66; i++)
            {
                int index = i;
                var handle = TweenClip
                    .Callback(() =>
                    {
                        Assert.Equal(0, index);
                        reset = TweenPlugin.Reset();
                        Assert.All(waits, wait => Assert.True(wait.IsCompletedSuccessfully));
                        Assert.Equal(0, TweenCallbackRegistry.LiveCount);
                        TweenClip.Callback(() => freshCalls++).Play().Complete();
                    })
                    .Play();
                waits.Add(handle.WaitAsync(TestContext.Current.CancellationToken));
                handle.OnTerminated(_ => terminations++);
                handle.Complete();
            }
            var outer = TweenPlugin.DrainCallbacks();
            Assert.Equal(1u, outer.Invoked);
            Assert.Empty(outer.Failures);
            Assert.Equal(66u, reset.Invoked);
            Assert.Equal(132u, reset.Released);
            Assert.Empty(reset.Failures);
            Assert.Equal(66, terminations);
            Assert.Equal(0, freshCalls);
            Assert.Equal(1u, TweenPlugin.DrainCallbacks().Invoked);
            Assert.Equal(1, freshCalls);
        });
    }

    private static void WithWorld(Action action)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "tween reset reports",
                "acacia_tween_reset_begin",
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

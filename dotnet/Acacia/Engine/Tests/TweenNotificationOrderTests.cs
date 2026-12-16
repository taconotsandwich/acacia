using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenNotificationOrderTests
{
    [Fact]
    public async Task PendingManagedWaitSettlesAtRetirementWhileUserCallbacksRemainDeferred()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "tween wait timing",
                "acacia_tween_definition_play",
                "acacia_test_world_install"
            )
        )
            return;
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            int called = 0;
            var handle = TweenClip.Delay(1).With(new() { Clock = TweenClock.Manual }).Play().OnComplete(() => called++);
            var handleWait = handle.WaitAsync(TestContext.Current.CancellationToken);
            var pending = handle.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.AdvanceManual(1);
            Assert.Equal(TweenOutcome.Completed, handleWait.Outcome());
            Assert.True(pending.IsCompletedSuccessfully);
            Assert.Equal(0, called);
            var terminal = handle.WaitAsync(TestContext.Current.CancellationToken);
            Assert.True(terminal.IsCompletedSuccessfully);
            Assert.Null(await terminal);
            Assert.Empty(TweenPlugin.DrainCallbacks().Failures);
            Assert.True(pending.IsCompletedSuccessfully);
            Assert.Equal(handleWait.Settled(), await pending);
            Assert.Equal(1, called);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void MarkersAndTerminationPreserveOrderAcrossLargeAndSmallNativeTicks()
    {
        if (!NativeFfiFixture.IsAvailable("tween notifications", "acacia_tween_clip_play", "acacia_test_world_install"))
            return;
        string[] expected = ["short end", "short terminated", "marker", "long end", "long terminated"];
        Assert.Equal(expected, Run([1]));
        Assert.Equal(expected, Run(Enumerable.Repeat(0.125, 8).ToArray()));
    }

    private static string[] Run(double[] steps)
    {
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var calls = new List<string>();
            var manual = new TweenSettings { Clock = TweenClock.Manual };
            TweenClip
                .Delay(0.5)
                .Append(TweenClip.Callback(() => calls.Add("marker")))
                .Append(TweenClip.Delay(0.25))
                .With(manual)
                .Play()
                .OnComplete(() => calls.Add("long end"))
                .OnTerminated(_ => calls.Add("long terminated"));
            TweenClip
                .Delay(0.25)
                .With(manual with { TimeScale = 2 })
                .Play()
                .OnComplete(() => calls.Add("short end"))
                .OnTerminated(_ => calls.Add("short terminated"));
            foreach (double step in steps)
                TweenPlugin.Advance(step);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            return calls.ToArray();
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}

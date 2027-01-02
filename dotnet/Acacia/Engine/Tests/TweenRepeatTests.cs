using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenRepeatTests
{
    [Fact]
    public void RepeatFactoriesUseTheReviewedCountingUnits()
    {
        Assert.Equal(TweenRepeat.Once, default);
        Assert.Equal(TweenRepeat.Once, TweenRepeat.Restart(1));
        Assert.Equal(1, TweenClip.Delay(1).With(new() { Repeat = TweenRepeat.Once }).Duration);
        Assert.Equal(3, TweenClip.Delay(1).With(new() { Repeat = TweenRepeat.Restart(3) }).Duration);
        Assert.Equal(6, TweenClip.Delay(1).With(new() { Repeat = TweenRepeat.Yoyo(3) }).Duration);
        Assert.Equal(6, TweenClip.Delay(1).With(new() { Repeat = TweenRepeat.Rewind(3) }).Duration);
        Assert.Equal(3, TweenClip.Delay(1).With(new() { Repeat = TweenRepeat.Incremental(3) }).Duration);
        Assert.Equal(
            (double)int.MaxValue * 2,
            TweenClip.Delay(1).With(new() { Repeat = TweenRepeat.Yoyo(int.MaxValue) }).Duration
        );
        Assert.Throws<TweenException>(() => TweenRepeat.Restart(0));
        Assert.Throws<TweenException>(() => TweenRepeat.Yoyo(0));
        Assert.Throws<TweenException>(() => TweenRepeat.Rewind(0));
        Assert.Throws<TweenException>(() => TweenRepeat.Incremental(0));
        Assert.Throws<TweenException>(() => TweenRepeat.Forever((TweenCycleMode)99));
    }

    [Theory]
    [InlineData(TweenCycleMode.Restart, 3)]
    [InlineData(TweenCycleMode.Yoyo, 6)]
    [InlineData(TweenCycleMode.Rewind, 6)]
    [InlineData(TweenCycleMode.Incremental, 3)]
    public void NativePlaybackCompletesEveryRequestedLegInEarlyUpdate(TweenCycleMode mode, ulong legs)
    {
        if (!NativeFfiFixture.IsAvailable("repeat playback", "acacia_tween_clip_play", "acacia_test_world_install"))
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var repeat = mode switch
            {
                TweenCycleMode.Restart => TweenRepeat.Restart(3),
                TweenCycleMode.Yoyo => TweenRepeat.Yoyo(3),
                TweenCycleMode.Rewind => TweenRepeat.Rewind(3),
                _ => TweenRepeat.Incremental(3),
            };
            int calls = 0;
            var handle = TweenClip
                .Delay(0.25)
                .With(
                    new()
                    {
                        Repeat = repeat,
                        Clock = TweenClock.Manual,
                        UpdatePhase = TweenUpdatePhase.EarlyUpdate,
                    }
                )
                .Play()
                .OnComplete(() => calls++);
            var handleWait = handle.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(10); // A different phase cannot advance this root.
            Assert.Equal(0, handle.GetSnapshot()!.Value.Elapsed);
            TweenPlugin.Advance(0.25 * legs - 0.125, TweenClock.Manual, TweenUpdatePhase.EarlyUpdate);
            Assert.True(handle.IsActive);
            TweenPlugin.Advance(0.125, TweenClock.Manual, TweenUpdatePhase.EarlyUpdate);
            Assert.Equal((long)legs, handleWait.Settled().CompletedCycles);
            Assert.Equal(TweenOutcome.Completed, handleWait.Outcome());
            Assert.Equal(1, calls);
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}

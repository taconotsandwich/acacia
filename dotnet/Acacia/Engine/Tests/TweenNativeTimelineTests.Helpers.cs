using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class TweenNativeTimelineTests
{
    [Fact]
    public void ImmediateHelpersShareTheTimelineAndKillRootsContainingFutureChildren()
    {
        WithWorld(() =>
        {
            var a = Entity();
            var b = Entity();
            var active = Tween.Position(a, Vector3.UnitX * 10, 1, Manual);
            var activeWait = active.WaitAsync(TestContext.Current.CancellationToken);
            var paused = TweenClip.Delay(3).Append(Move(b, 20)).With(Manual).Play();
            var pausedWait = paused.WaitAsync(TestContext.Current.CancellationToken);
            paused.Pause();
            var scale = Tween.UniformScale(b, 2, 1, Manual);
            var scaleWait = scale.WaitAsync(TestContext.Current.CancellationToken);
            Assert.Equal(3u, Tween.ActiveCount);
            TweenPlugin.Advance(0.5);
            Assert.Equal(5, X(a));
            Assert.Equal(0, X(b));
            Assert.Equal(new Vector3(1.5f), new Transform3D(b).LocalScale);
            Tween.KillAll(b);
            TweenPlugin.DrainCompletions();
            Assert.Equal(1u, Tween.ActiveCount);
            Assert.Equal(TweenOutcome.Killed, pausedWait.Outcome());
            Assert.Equal(TweenOutcome.Killed, scaleWait.Outcome());
            Assert.True(active.IsActive);
            var replacement = Move(a, 0).With(Manual).Play();
            TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.Replaced, activeWait.Outcome());
            Tween.KillAll(a);
            TweenPlugin.DrainCompletions();
            Assert.False(replacement.IsActive);
            Assert.Equal(0u, Tween.ActiveCount);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }
}

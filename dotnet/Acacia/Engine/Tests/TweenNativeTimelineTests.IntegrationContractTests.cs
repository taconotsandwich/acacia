using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class TweenNativeTimelineTests
{
    [Theory]
    [InlineData(1, 10)]
    [InlineData(4, 15)]
    public void MarkerSideEffectsFollowDispatchBoundaries(int steps, float expected)
    {
        WithWorld(() =>
        {
            var entity = Entity();
            TweenClip
                .Delay(0.25)
                .Append(
                    TweenClip.Callback(() =>
                    {
                        var transform = new Transform3D(entity);
                        transform.LocalPosition = Vector3.UnitX * 10;
                    })
                )
                .Append(TweenClip.Delay(0.25))
                .Append(Move(entity, 20))
                .With(Manual)
                .Play();
            for (int i = 0; i < steps; i++)
                TweenPlugin.Advance(1.0 / steps);
            Assert.Equal(expected, X(entity));
        });
    }

    [Fact]
    public void RootSchedulingAndReplacementGovernAllChildren()
    {
        WithWorld(() =>
        {
            var a = Entity();
            var b = Entity();
            var old = Move(a, 5).Play();
            var oldWait = old.WaitAsync(TestContext.Current.CancellationToken);
            Assert.Equal(
                StatusCode.Ok,
                NativeMethods.acacia_tween_advance(0, TweenClock.Game.NativeKind, (byte)TweenUpdatePhase.Update)
            );
            var child = Move(a, 10)
                .With(
                    new()
                    {
                        Clock = TweenClock.Real,
                        UpdatePhase = TweenUpdatePhase.EarlyUpdate,
                        Conflict = TweenConflictPolicy.Reject,
                    }
                );
            var root = TweenClip
                .Sequence()
                .Append(child)
                .Join(Move(b, 20))
                .With(Manual with { UpdatePhase = TweenUpdatePhase.LateUpdate })
                .Play();
            var rootWait = root.WaitAsync(TestContext.Current.CancellationToken);
            Assert.Equal(
                StatusCode.Ok,
                NativeMethods.acacia_tween_advance(0.5, TweenClock.Real.NativeKind, (byte)TweenUpdatePhase.EarlyUpdate)
            );
            Assert.Equal(0, root.GetSnapshot()!.Value.Elapsed);
            Assert.True(old.IsActive);
            TweenPlugin.Advance(0.5, phase: TweenUpdatePhase.LateUpdate);
            Assert.Equal(TweenOutcome.Replaced, oldWait.Outcome());
            Assert.Equal(5, X(a));
            Assert.Equal(10, X(b));
            Move(a, 30).With(Manual).Play();
            TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.Replaced, rootWait.Outcome());
            TweenPlugin.Advance(0.5);
            Assert.Equal(10, X(b));
        });
    }

    [Fact]
    public void CustomNamedClockAdvancesIndependentlyFromManualAndBuiltInClocks()
    {
        WithWorld(() =>
        {
            var cutsceneEntity = Entity();
            var gameEntity = Entity();
            var cutsceneClock = TweenClock.Named("cutscene");
            var cutscene = Move(cutsceneEntity, 10).With(new() { Clock = cutsceneClock }).Play();
            var game = Move(gameEntity, 10).With(new() { Clock = TweenClock.Game }).Play();

            TweenPlugin.Advance(0.5, cutsceneClock);
            Assert.Equal(5f, X(cutsceneEntity));
            Assert.Equal(0f, X(gameEntity));
            Assert.True(cutscene.IsActive);
            Assert.True(game.IsActive);

            TweenPlugin.Advance(0.5, cutsceneClock);
            Assert.Equal(10f, X(cutsceneEntity));
            Assert.False(cutscene.IsActive);
            Assert.Equal(0f, X(gameEntity));
        });
    }
}

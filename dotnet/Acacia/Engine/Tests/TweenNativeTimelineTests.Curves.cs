using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class TweenNativeTimelineTests
{
    [Fact]
    public void CurvesBakeOnceAndEvaluateDeterministicallyThroughTheNativeTimeline()
    {
        WithWorld(() =>
        {
            int calls = 0;
            var curve = Curve<float>.Bake(
                t =>
                {
                    calls++;
                    return t * t;
                },
                5
            );
            Assert.Equal(5, calls);
            Assert.Equal(0.15625f, curve.Sample(0.375f));
            var entity = Entity();
            var clip = TweenClip.To(
                TweenTargets.LocalPosition3D(entity),
                Vector3.UnitX * 10,
                1,
                Manual with
                {
                    Curve = curve,
                    Repeat = TweenRepeat.Yoyo(1),
                }
            );
            var handle = clip.Play();
            TweenPlugin.Advance(1.25);
            Assert.Equal(9.375f, X(entity));
            Assert.Equal(5, calls);
            handle.Kill();
            TweenPlugin.DrainCompletions();
            new Transform3D(entity).LocalPosition = Vector3.Zero;
            clip.With(Manual with { Curve = curve, Repeat = TweenRepeat.Rewind(1) }).Play();
            TweenPlugin.Advance(1.25);
            Assert.Equal(5.625f, X(entity));
        });
    }

    [Fact]
    public void HermiteTangentsAndParameterizedEasingUseTheSharedEvaluator()
    {
        WithWorld(() =>
        {
            var curve = Curve<float>.CreateNormalized(
                [new(0, 0, 0, 0), new(0.25f, 0.0625f, 0.5f, 0.5f), new(1, 1, 2, 2)],
                CurveInterpolation.CubicHermite
            );
            Assert.Equal(0.25f, curve.Sample(0.5f));
            Assert.Equal(0.015625f, curve.Sample(0.125f));
            var entity = Entity();
            var ease = Ease.Back(EaseDirection.Out, 2);
            TweenClip
                .To(TweenTargets.LocalPosition3D(entity), Vector3.UnitX * 10, 1, Manual with { Ease = ease })
                .Play();
            TweenPlugin.Advance(0.75);
            Assert.Equal(10 * ease.Evaluate(0.75f), X(entity), 5);
            Assert.True(X(entity) > 10);
            Assert.Equal(0, Ease.Elastic(EaseDirection.In, 2, 0.5f).Evaluate(0));
            Assert.Equal(1, Ease.Elastic(EaseDirection.Out, 2, 0.5f).Evaluate(1));
            Assert.Throws<ArgumentOutOfRangeException>(() => Ease.Elastic(EaseDirection.In, 1, 0));
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                Curve<float>.CreateNormalized(
                    [
                        new(0, float.MaxValue, float.MaxValue, float.MaxValue),
                        new(1, float.MaxValue, -float.MaxValue, -float.MaxValue),
                    ],
                    CurveInterpolation.CubicHermite
                )
            );
            Assert.Throws<ArgumentOutOfRangeException>(() => Curve<float>.Bake(_ => float.NaN, 2));
        });
    }
}

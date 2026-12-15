using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenEffectTests
{
    [Fact]
    public void PunchUsesTheScheduledBaselineAndCompletesAtThatValue()
    {
        WithWorld(() =>
        {
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var target = TweenTargets.LocalPosition3D(entity);
            var effect = TweenEffects.Punch(target, Vector3.UnitX * 2, 1, new(1, 0));
            var handle = TweenClip
                .To(target, Vector3.UnitX * 10, 1)
                .Append(effect)
                .With(new() { Clock = TweenClock.Manual })
                .Play();
            var handleWait = handle.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(1.25);
            Assert.Equal(11.5f, new Transform3D(entity).LocalPosition.X);
            handle.Complete();
            Assert.Equal(10, new Transform3D(entity).LocalPosition.X);
            Assert.Equal(TweenOutcome.Completed, handleWait.Outcome());
        });
    }

    [Fact]
    public void SeededShakeIsStableAcrossNativeTickPartitionAndSeeking()
    {
        WithWorld(() =>
        {
            Vector3 Run(uint seed, params double[] steps)
            {
                var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
                var clip = TweenEffects.Shake(
                    TweenTargets.LocalPosition3D(entity),
                    new Vector3(3),
                    1,
                    new(8, 0.5f, seed)
                );
                var handle = clip.With(new() { Clock = TweenClock.Manual }).Play();
                foreach (double step in steps)
                    TweenPlugin.Advance(step);
                Vector3 sample = new Transform3D(entity).LocalPosition;
                handle.Seek(0.125);
                handle.Seek(0.375);
                Assert.Equal(sample, new Transform3D(entity).LocalPosition);
                handle.Complete();
                Assert.Equal(Vector3.Zero, new Transform3D(entity).LocalPosition);
                return sample;
            }
            Vector3 first = Run(123, 0.375);
            Assert.Equal(first, Run(123, 0.125, 0.125, 0.125));
            Assert.NotEqual(first, Run(456, 0.375));
            Assert.InRange(first.Length(), 0, 3 * MathF.Sqrt(3));
        });
    }

    [Fact]
    public void EffectsRejectUnsupportedTypesAndInvalidTimingBeforeNativeCalls()
    {
        var target = TweenTarget<Vector3>.Named("position");
        Assert.Throws<TweenException>(() => TweenEffects.Shake(target, Vector3.One, 1, new(0, 0, 1)));
        Assert.Throws<TweenException>(() => TweenEffects.Punch(target, Vector3.One, 1, new(1, float.NaN)));
        Assert.Throws<TweenException>(() =>
            TweenEffects.Punch(target, Vector3.One, double.MaxValue, new(float.MaxValue, 0))
        );
        Assert.Throws<TweenException>(() =>
            TweenEffects.Punch(TweenTarget<Quaternion>.Named("rotation"), Quaternion.Identity, 1, new(1, 0))
        );
        Assert.Throws<TweenException>(() => TweenEffects.Punch(target, new Vector3(float.NaN), 1, new(1, 0)));
    }

    private static void WithWorld(Action action)
    {
        if (!NativeFfiFixture.IsAvailable("tween effects", "acacia_tween_clip_play", "acacia_test_world_install"))
            return;
        TweenCallbackRegistry.Clear();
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

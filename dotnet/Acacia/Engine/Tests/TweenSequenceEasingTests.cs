using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenSequenceEasingTests
{
    [Fact]
    public void SequenceEasingControlsChildActivationAndIndependentMarkerOrdering()
    {
        WithWorld(() =>
        {
            foreach (bool partition in new[] { false, true })
            {
                var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
                var events = new List<int>();
                var target = TweenTargets.LocalPosition3D(entity);
                var handle = TweenClip
                    .To(target, Vector3.UnitX * 10, 1)
                    .Append(TweenClip.Callback(() => events.Add(1)))
                    .Append(TweenClip.To(target, Vector3.UnitX * 20, 1))
                    .With(new() { Ease = Ease.InQuad, Clock = TweenClock.Manual })
                    .Play();
                TweenClip
                    .Delay(1.25)
                    .Append(TweenClip.Callback(() => events.Add(2)))
                    .With(new() { Clock = TweenClock.Manual })
                    .Play();
                if (partition)
                    for (int i = 0; i < 12; i++)
                        TweenPlugin.Advance(0.125);
                else
                    TweenPlugin.Advance(1.5);
                Assert.Equal(11.25f, new Transform3D(entity).LocalPosition.X, 4);
                Assert.Equal(new[] { 2, 1 }, events);
                handle.Seek(0.5);
                Assert.Equal(1.25f, new Transform3D(entity).LocalPosition.X, 4);
                handle.Seek(1.5);
                handle.Complete();
                TweenPlugin.DrainCompletions();
                Assert.Equal(20, new Transform3D(entity).LocalPosition.X);
                Assert.Equal(new[] { 2, 1 }, events);
            }
        });
    }

    [Fact]
    public void SerializedOscillatingSequenceCrossesMarkersAndRestoresFutureTargets()
    {
        WithWorld(() =>
        {
            var first = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var second = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var curve = Curve<float>.CreateNormalized(
                [new(0, 0), new(0.25f, 1), new(0.5f, 0), new(1, 1)],
                CurveInterpolation.Linear
            );
            var clip = TweenClip
                .To(TweenTarget<Vector3>.Named("first"), Vector3.UnitX * 10, 1)
                .Append(TweenClip.To(TweenTarget<Vector3>.Named("second"), Vector3.UnitX * 20, 1))
                .Insert(1, TweenClip.Callback("marker"))
                .With(new() { Curve = curve, Clock = TweenClock.Manual });
            clip = TweenClip.Deserialize(clip.Serialize());
            int markers = 0;
            var bindings = new TweenBindings()
                .BindTarget("first", TweenTargets.LocalPosition3D(first))
                .BindTarget("second", TweenTargets.LocalPosition3D(second))
                .BindCallback("marker", () => markers++);
            var handle = clip.Play(bindings);
            TweenPlugin.Advance(0.5);
            Assert.Equal(20, new Transform3D(second).LocalPosition.X);
            TweenPlugin.Advance(0.5);
            Assert.Equal(0, new Transform3D(first).LocalPosition.X);
            Assert.Equal(0, new Transform3D(second).LocalPosition.X);
            TweenPlugin.Advance(1);
            Assert.Equal(3, markers);
            Assert.False(handle.IsActive);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    private static void WithWorld(Action action)
    {
        if (!NativeFfiFixture.IsAvailable("sequence easing", "acacia_tween_clip_play", "acacia_test_world_install"))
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

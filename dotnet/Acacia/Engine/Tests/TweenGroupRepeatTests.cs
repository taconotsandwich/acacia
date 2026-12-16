using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenGroupRepeatTests
{
    [Fact]
    public void IncrementalSequencesCarryTheirNetDisplacementAcrossLargeTicksAndSeeks()
    {
        WithWorld(() =>
        {
            foreach (bool partition in new[] { false, true })
            {
                var entity = Entity();
                var position = TweenTargets.LocalPosition3D(entity);
                int markers = 0;
                var clip = TweenClip
                    .To(position, Vector3.UnitX * 10, 1)
                    .Append(TweenClip.To(position, Vector3.UnitX * 20, 1))
                    .Append(TweenClip.Callback(() => markers++))
                    .With(new() { Repeat = TweenRepeat.Incremental(3), Clock = TweenClock.Manual });
                var handle = clip.Play();
                if (partition)
                    for (int i = 0; i < 18; i++)
                        TweenPlugin.Advance(0.25);
                else
                    TweenPlugin.Advance(4.5);
                var transform = new Transform3D(entity);
                Assert.Equal(45, transform.LocalPosition.X);
                Assert.Equal(2, markers);
                Assert.Equal(2ul, handle.GetSnapshot()!.Value.CompletedCycles);
                handle.Seek(0.5);
                Assert.Equal(5, transform.LocalPosition.X);
                handle.Seek(4.5);
                Assert.Equal(45, transform.LocalPosition.X);
                handle.Complete();
                TweenPlugin.DrainCompletions();
                Assert.Equal(60, transform.LocalPosition.X);
                Assert.Equal(3, markers);
            }
        });
    }

    [Fact]
    public void NestedSerializedGroupsAndPreviewUseTheSameIncrementalEvaluator()
    {
        WithWorld(() =>
        {
            var settings = new TweenSettings { Repeat = TweenRepeat.Incremental(2), Clock = TweenClock.Manual };
            var inner = TweenClip
                .Sequence()
                .Append(TweenClip.To(TweenTarget<Vector3>.Named("position"), Vector3.UnitX * 10, 1))
                .With(settings);
            var clip = TweenClip.Deserialize(
                TweenClip
                    .Sequence()
                    .Append(inner)
                    .With(settings with { Repeat = TweenRepeat.Incremental(3) })
                    .Serialize()
            );
            var entity = Entity();
            var bindings = new TweenBindings().BindTarget("position", TweenTargets.LocalPosition3D(entity));
            using (var preview = TweenPreview.Begin(clip, bindings))
            {
                foreach (var (time, x) in new[] { (3.5, 35f), (0.5, 5f), (5.5, 55f), (2.5, 25f) })
                {
                    preview.Seek(time);
                    Assert.Equal(x, new Transform3D(entity).LocalPosition.X);
                }
            }
            Assert.Equal(0, new Transform3D(entity).LocalPosition.X);
            var handle = clip.Play(bindings);
            TweenPlugin.Advance(3.5);
            Assert.Equal(35, new Transform3D(entity).LocalPosition.X);
            handle.Complete();
            Assert.Equal(60, new Transform3D(entity).LocalPosition.X);
        });
    }

    private static EntityRef Entity() => new(NativeMethods.acacia_node_create_with_dimension(2));

    private static void WithWorld(Action action)
    {
        if (
            !NativeFfiFixture.IsAvailable("group repetition", "acacia_tween_preview_begin", "acacia_test_world_install")
        )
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

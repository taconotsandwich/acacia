using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenPreparedClipTests
{
    private static TweenClip Clip() =>
        TweenClip
            .To(TweenTarget<Vector3>.Named("position"), Vector3.UnitX * 10, 1)
            .Append(TweenClip.Callback("done"))
            .With(new() { Clock = TweenClock.Manual });

    private static TweenBindings Bind(EntityRef entity, Action callback) =>
        new TweenBindings().BindTarget("position", TweenTargets.LocalPosition3D(entity)).BindCallback("done", callback);

    private static EntityRef Entity(float x = 0)
    {
        var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
        new Transform3D(entity).LocalPosition = Vector3.UnitX * x;
        return entity;
    }

    [Fact]
    public void ReplaysUseFreshBindingsCallbacksAndIndependentCaptures()
    {
        WithWorld(() =>
        {
            var clip = Clip();
            var a = Entity();
            var b = Entity(4);
            int first = 0,
                second = 0,
                replayed = 0;
            var bindings = Bind(a, () => first++);
            var left = clip.Play(bindings);
            bindings.BindTarget("position", TweenTargets.LocalPosition3D(b)).BindCallback("done", () => second++);
            var right = clip.Play(bindings);
            Assert.NotEqual(left.Id, right.Id);
            TweenPlugin.Advance(0.5);
            Assert.Equal(5, new Transform3D(a).LocalPosition.X);
            Assert.Equal(7, new Transform3D(b).LocalPosition.X);
            TweenPlugin.Advance(0.5);
            Assert.Equal(1, first);
            Assert.Equal(1, second);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            new Transform3D(a).LocalPosition = Vector3.UnitX * 6;
            clip.Play(Bind(a, () => replayed++));
            TweenPlugin.Advance(0.5);
            Assert.Equal(8, new Transform3D(a).LocalPosition.X);
            TweenPlugin.Advance(0.5);
            Assert.Equal(1, replayed);
            Assert.Equal(1, first);
            Assert.Equal(1, second);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void FailedBindingReleasesRegistrationsAndLeavesDefinitionReusable()
    {
        WithWorld(() =>
        {
            int calls = 0;
            var clip = TweenClip.Callback(() => calls++).Append(Clip()).With(new() { Clock = TweenClock.Manual });
            Assert.Throws<TweenException>(() => clip.Play());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            var entity = Entity();
            Assert.Throws<TweenException>(() =>
                clip.Play(new TweenBindings().BindTarget("position", TweenTargets.LocalPosition3D(entity)))
            );
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            clip.Play(Bind(entity, () => calls++));
            TweenPlugin.Advance(1);
            Assert.Equal(2, calls);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void PreparedClipSurvivesSessionResetAndWorldReplacement()
    {
        var clip = Clip();
        int calls = 0;
        WithWorld(() =>
        {
            var entity = Entity();
            var old = clip.Play(Bind(entity, () => calls++));
            var oldWait = old.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Reset();
            Assert.Equal(TweenOutcome.SessionReset, oldWait.Outcome());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            clip.Play(Bind(entity, () => calls++));
            TweenPlugin.Advance(1);
            Assert.Equal(1, calls);
        });
        WithWorld(() =>
        {
            var entity = Entity(2);
            clip.Play(Bind(entity, () => calls++));
            TweenPlugin.Advance(0.5);
            Assert.Equal(6, new Transform3D(entity).LocalPosition.X);
            TweenPlugin.Advance(0.5);
            Assert.Equal(2, calls);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Theory]
    [InlineData(0)]
    [InlineData(8)]
    [InlineData(129)]
    public void FailedRegistrationBatchesReleaseEveryEntryAndReplay(int markers)
    {
        WithWorld(() =>
        {
            int calls = 0;
            var clip = TweenClip.Sequence();
            for (int i = 0; i < markers; i++)
                clip = clip.Append(TweenClip.Callback(() => calls++));
            clip = clip.Append(TweenClip.Callback("last")).With(new() { Clock = TweenClock.Manual });
            for (int attempt = 0; attempt < 3; attempt++)
            {
                Assert.Throws<TweenException>(() => clip.Play());
                Assert.Equal(0, TweenCallbackRegistry.LiveCount);
                clip.Play(new TweenBindings().BindCallback("last", () => calls++));
                TweenPlugin.Advance(0);
                Assert.Equal((attempt + 1) * (markers + 1), calls);
                Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            }
        });
    }

    [Fact]
    public void ReleasingPreparedDefinitionDoesNotInvalidateRunningPlayback()
    {
        WithWorld(() =>
        {
            int calls = 0;
            var entity = Entity();
            var clip = Clip();
            var handle = clip.Play(Bind(entity, () => calls++));
            var handleWait = handle.WaitAsync(TestContext.Current.CancellationToken);
            clip.Prepared.Dispose();
            TweenPlugin.Advance(1);
            Assert.Equal(10, new Transform3D(entity).LocalPosition.X);
            Assert.Equal(1, calls);
            Assert.Equal(TweenOutcome.Completed, handleWait.Outcome());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    private static void WithWorld(Action action)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "prepared tween clips",
                "acacia_tween_definition_create",
                "acacia_tween_definition_play",
                "acacia_tween_definition_release",
                "acacia_test_world_install"
            )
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

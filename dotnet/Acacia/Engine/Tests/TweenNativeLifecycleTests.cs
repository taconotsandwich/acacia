using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenNativeLifecycleTests
{
    private static bool Available => NativeFfiFixture.IsAvailable("tween",
        "acacia_tween_init", "acacia_tween_create_position",
        "acacia_tween_drain_completions", "acacia_test_world_install");

    [Fact]
    public void InitializingTwicePreservesActiveCallbacks()
    {
        if (!Available) return;
        WithWorld(() =>
        {
            TweenPlugin.Initialize(4);
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            int invoked = 0;
            var handle = Tween.Position(entity, Vector3.One, 1).OnComplete(() => invoked++);
            TweenPlugin.Initialize(4);
            Assert.True(handle.IsActive());
            handle.Complete();
            TweenPlugin.DrainCompletions();
            Assert.Equal(1, invoked);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void TypedStartValuesValidateAgainstTheNativeTarget()
    {
        if (!Available) return;
        WithWorld(() =>
        {
            TweenPlugin.Initialize(8);
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var position = Tween.Position(entity, Vector3.One, 1);
            position.SetFrom(new Vector3(2, 3, 4));
            Assert.Throws<ArgumentException>(() => position.SetFrom(1f));
            Assert.Throws<ArgumentException>(() => position.SetFrom(Vector4.One));
            Assert.Throws<ArgumentException>(() => position.SetFrom(Quaternion.Identity));
            var rotation = Tween.Rotation(entity, Quaternion.Identity, 1);
            rotation.SetFrom(Quaternion.Identity);
            rotation.SetFrom(new Quaternion(0, 0, 0, float.MaxValue));
            Assert.Throws<ArgumentOutOfRangeException>(() => rotation.SetFrom(default(Quaternion)));
            Assert.Throws<ArgumentException>(() => rotation.SetFrom(Vector3.Zero));
            Tween.UniformScale(entity, 2, 1).SetFrom(0.5f);
            TweenPlugin.Reset();
        });
    }

    [Fact]
    public void ResetReleasesPendingAndActiveCallbacksAndKeepsOldHandlesStale()
    {
        if (!Available) return;
        WithWorld(() =>
        {
            TweenPlugin.Initialize(8);
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            int invoked = 0;
            Tween.Position(entity, Vector3.One, 1).OnComplete(() => invoked++).Complete();
            var active = Tween.Position(entity, Vector3.One, 1).OnComplete(() => invoked++);
            TweenPlugin.Reset();
            Assert.Equal(0, invoked);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            Assert.Equal(0u, Tween.ActiveCount);
            var fresh = Tween.Position(entity, Vector3.One, 1).OnComplete(() => invoked++);
            Assert.False(active.IsActive());
            active.Kill();
            Assert.True(fresh.IsActive());
            fresh.Complete();
            TweenPlugin.DrainCompletions();
            Assert.Equal(1, invoked);
            TweenPlugin.Reset();
        });
    }

    [Fact]
    public void RepeatedKillReclaimsBothCallbackOwners()
    {
        if (!Available) return;
        WithWorld(() =>
        {
            TweenPlugin.Initialize(4);
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            int invoked = 0;
            for (int i = 0; i < 32; i++)
            {
                Tween.Position(entity, Vector3.One, 1).OnComplete(() => invoked++).Kill();
                TweenPlugin.DrainCompletions();
                Assert.Equal(0, TweenCallbackRegistry.LiveCount);
                Assert.Equal(0u, Tween.ActiveCount);
            }
            Assert.Equal(0, invoked);
        });
    }

    [Fact]
    public void ReplacementAtFullCapacityReleasesOldDelegate()
    {
        if (!Available) return;
        WithWorld(() =>
        {
            TweenPlugin.Initialize(4); // One callback reservation.
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            int oldInvocations = 0, newInvocations = 0;
            var handle = Tween.Position(entity, Vector3.One, 1)
                .OnComplete(() => oldInvocations++);
            handle.OnComplete(() => newInvocations++);
            TweenPlugin.DrainCompletions();
            Assert.Equal(1, TweenCallbackRegistry.LiveCount);
            handle.Complete();
            TweenPlugin.DrainCompletions();
            Assert.Equal(0, oldInvocations);
            Assert.Equal(1, newInvocations);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void NativeBatchSurvivesAThrowingFirstCallback()
    {
        if (!Available) return;
        WithWorld(() =>
        {
            TweenPlugin.Initialize(256);
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            int invoked = 0;
            for (int i = 0; i < 64; i++)
            {
                int index = i;
                Tween.Position(entity, Vector3.One, 1).OnComplete(() =>
                {
                    invoked++;
                    if (index == 0) throw new InvalidOperationException("first callback");
                }).Complete();
            }
            var error = Assert.Throws<AggregateException>(TweenPlugin.DrainCompletions);
            Assert.Single(error.InnerExceptions);
            Assert.Equal(64, invoked);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            TweenPlugin.DrainCompletions();
            Assert.Equal(64, invoked);
        });
    }

    private static void WithWorld(Action test)
    {
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try { test(); }
        finally
        {
            TweenCallbackRegistry.Clear();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}

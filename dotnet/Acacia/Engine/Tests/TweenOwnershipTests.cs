using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenOwnershipTests
{
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    private static TweenClip Move(EntityRef entity, float to, double duration = 1) =>
        TweenClip.To(TweenTargets.LocalPosition3D(entity), Vector3.UnitX * to, duration, Manual);

    private static float X(EntityRef entity) => new Transform3D(entity).LocalPosition.X;

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void DelayedClaimsPreserveEarlierValuesMarkersAndRetirementTime(bool small)
    {
        WithWorld(entity =>
        {
            var delayed = Move(entity, 20).With(Manual with { Delay = 0.5 }).Play();
            int calls = 0;
            var prior = Move(entity, 10).Insert(0.4, TweenClip.Callback(() => calls++)).With(Manual).Play();
            var priorWait = prior.WaitAsync(TestContext.Current.CancellationToken);
            Assert.True(prior.IsActive && delayed.IsActive);
            if (small)
                for (int i = 0; i < 3; i++)
                    TweenPlugin.Advance(0.25);
            else
                TweenPlugin.Advance(0.75);
            Assert.Equal(8.75f, X(entity), 4);
            var result = priorWait.Settled();
            Assert.Equal(TweenOutcome.Replaced, result.Outcome);
            Assert.Equal(0.5, result.Elapsed, 12);
            Assert.Equal(1, calls);
        });
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void NaturalCompletionAtTheClaimBoundaryKeepsItsOutcome(bool pendingFirst)
    {
        WithWorld(entity =>
        {
            var pending = Move(entity, 20).With(Manual with { Delay = 0.5 });
            TweenHandle old,
                next;
            if (pendingFirst)
            {
                next = pending.Play();
                old = Move(entity, 5, 0.5).Play();
            }
            else
            {
                old = Move(entity, 5, 0.5).Play();
                next = pending.Play();
            }
            var oldWait = old.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(0.75);
            Assert.Equal(TweenOutcome.Completed, oldWait.Outcome());
            Assert.True(next.IsActive);
            Assert.Equal(8.75f, X(entity), 4);
        });
    }

    [Fact]
    public void DeferredRejectTerminatesTheRequestAndPreservesItsOwner()
    {
        WithWorld(entity =>
        {
            var reject = Move(entity, 20)
                .With(Manual with { Delay = 0.5, Conflict = TweenConflictPolicy.Reject })
                .Play();
            var rejectWait = reject.WaitAsync(TestContext.Current.CancellationToken);
            var owner = Move(entity, 10, 2).Play();
            TweenPlugin.Advance(0.25);
            Assert.True(reject.IsActive && owner.IsActive);
            TweenPlugin.Advance(0.5);
            Assert.Equal(TweenOutcome.ConflictRejected, rejectWait.Outcome());
            Assert.True(owner.IsActive);
            Assert.Equal(3.75f, X(entity), 4);
        });
    }

    [Fact]
    public void SeekClaimsOnlyReachedFieldsAndCapturesTheirActualStart()
    {
        WithWorld(entity =>
        {
            var next = Move(entity, 10).With(Manual with { Delay = 1 }).Play();
            var prior = Move(entity, 10).Play();
            var priorWait = prior.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(0.25);
            next.Seek(0);
            Assert.Equal(2.5f, X(entity));
            Assert.True(prior.IsActive);
            next.Seek(1.5);
            Assert.Equal(TweenOutcome.Replaced, priorWait.Outcome());
            Assert.Equal(6.25f, X(entity));
            next.Seek(0);
            Assert.Equal(2.5f, X(entity));
        });
    }

    [Fact]
    public void FinalZeroDurationChildWritesBeforeItsRootCompletes()
    {
        WithWorld(entity =>
        {
            var old = Move(entity, 5, 0.5).Append(Move(entity, 10, 0)).With(Manual).Play();
            var oldWait = old.WaitAsync(TestContext.Current.CancellationToken);
            var next = Move(entity, 20).With(Manual with { Delay = 0.5 }).Play();
            TweenPlugin.Advance(0.75);
            Assert.Equal(TweenOutcome.Completed, oldWait.Outcome());
            Assert.True(next.IsActive);
            Assert.Equal(12.5f, X(entity), 4);
        });
    }

    [Fact]
    public void RecycledSlotsDoNotChangeReplaceOrCoexistPrecedence()
    {
        foreach (bool recycle in new[] { false, true })
        foreach (var policy in new[] { TweenConflictPolicy.Replace, TweenConflictPolicy.Coexist })
            WithWorld(entity =>
            {
                TweenHandle spare = recycle ? TweenClip.Delay(10).With(Manual).Play() : default;
                var old = Move(entity, 10, 2).Play();
                TweenPlugin.Advance(0.25);
                if (spare.IsActive)
                    spare.Kill();
                var next = TweenClip
                    .FromTo(
                        TweenTargets.LocalPosition3D(entity),
                        Vector3.Zero,
                        Vector3.UnitX * 20,
                        1,
                        Manual with
                        {
                            Conflict = policy,
                        }
                    )
                    .Play();
                TweenPlugin.Advance(0.25);
                Assert.Equal(5, X(entity));
                Assert.True(next.IsActive);
                Assert.Equal(policy == TweenConflictPolicy.Coexist, old.IsActive);
            });
    }

    [Fact]
    public void FullCapacityAdmissionPreservesTheExistingOwner()
    {
        WithWorld(entity =>
        {
            TweenPlugin.Initialize(1);
            var old = Move(entity, 10).Play();
            Assert.Throws<TweenException>(() => Move(entity, 20).With(Manual with { Delay = 0.5 }).Play());
            Assert.True(old.IsActive);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            TweenPlugin.Advance(0.5);
            Assert.Equal(5, X(entity));
        });
    }

    [Fact]
    public void ExplicitStartsWaitForActivationAndSeekRestoresNonuniformScale()
    {
        WithWorld(entity =>
        {
            new Transform3D(entity).LocalScale = new(2, 3, 4);
            var scale = TweenClip.To(TweenTargets.UniformScale3D(entity), 10f, 1, Manual with { Delay = 1 }).Play();
            scale.Seek(1.5);
            scale.Seek(0);
            Assert.Equal(new Vector3(2, 3, 4), new Transform3D(entity).LocalScale);
            var explicitStart = TweenClip
                .FromTo(
                    TweenTargets.LocalPosition3D(entity),
                    Vector3.UnitX * 50,
                    Vector3.UnitX * 100,
                    1,
                    Manual with
                    {
                        Delay = 0.5,
                    }
                )
                .Play();
            Move(entity, 10).Play();
            TweenPlugin.Advance(0.25);
            Assert.Equal(2.5f, X(entity));
            TweenPlugin.Advance(0.5);
            Assert.Equal(62.5f, X(entity));
            explicitStart.Seek(0);
            Assert.Equal(5, X(entity));
        });
    }

    [Fact]
    public void FinalWorldValuesFollowParentChangesAtTheSameBoundary()
    {
        WithWorld(parent =>
        {
            var child = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_entity_set_parent(child.Inner, parent.Inner));
            var handle = TweenClip
                .To(TweenTargets.WorldPosition3D(child), Vector3.UnitX * 10, 1)
                .Append(Move(parent, 100, 0))
                .With(Manual)
                .Play();
            var handleWait = handle.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(1);
            Assert.Equal(TweenOutcome.Completed, handleWait.Outcome());
            Assert.Equal(100, X(parent));
            Assert.Equal(-90, X(child));
        });
    }

    private static void WithWorld(Action<EntityRef> action)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "tween activation ownership",
                "acacia_tween_clip_play",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action(new EntityRef(NativeMethods.acacia_node_create_with_dimension(2)));
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}

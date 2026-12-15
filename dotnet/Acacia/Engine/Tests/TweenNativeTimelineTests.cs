using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class TweenNativeTimelineTests
{
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    [Fact]
    public void SequenceOwnsRealComponentWritesAndCapturesLaterStarts()
    {
        WithWorld(() =>
        {
            var a = Entity();
            var b = Entity();
            var clip = Move(a, 10).Append(TweenClip.Delay(0.5)).Append(Move(b, 20));
            TweenPlugin.Advance(1);
            Assert.Equal(0, X(a));
            var handle = clip.With(Manual).Play();
            var handleWait = handle.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(0.5);
            Assert.Equal(5, X(a));
            Assert.Equal(0, X(b));
            TweenPlugin.Advance(1);
            Assert.Equal(10, X(a));
            Assert.Equal(0, X(b));
            TweenPlugin.Advance(0.5);
            Assert.Equal(10, X(b));
            TweenPlugin.Advance(0.5);
            Assert.Equal(20, X(b));
            Assert.Equal(TweenOutcome.Completed, handleWait.Outcome());

            Move(a, 20).Append(Move(a, 30)).With(Manual).Play();
            TweenPlugin.Advance(1.5);
            Assert.Equal(25, X(a));
        });
    }

    [Fact]
    public void RepeatedMarkersAndThrowingObserversReleaseEveryDelegate()
    {
        WithWorld(() =>
        {
            int calls = 0,
                terminated = 0;
            var clip = TweenClip.Sequence();
            for (int i = 0; i < 64; i++)
            {
                int index = i;
                clip = clip.Append(
                    TweenClip.Callback(() =>
                    {
                        calls++;
                        if (index == 0)
                            throw new InvalidOperationException("marker");
                    })
                );
            }
            clip = clip.Append(TweenClip.Delay(0.5)).With(Manual with { Repeat = TweenRepeat.Restart(2) });
            var handle = clip.Play()
                .OnComplete(() => throw new InvalidOperationException("complete"))
                .OnTerminated(_ => terminated++);
            var wait = handle.WaitAsync(TestContext.Current.CancellationToken);
            Assert.Throws<AggregateException>(() => TweenPlugin.Advance(1));
            Assert.Equal(128, calls);
            Assert.Equal(1, terminated);
            Assert.True(wait.IsCompletedSuccessfully);
            Assert.Equal(TweenOutcome.Completed, wait.Outcome());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            TweenPlugin.DrainCompletions();
            Assert.Equal(128, calls);
        });
    }

    [Fact]
    public void ActivationReplacementRetainsResultsAndCancellationReapsPausedRoots()
    {
        WithWorld(() =>
        {
            TweenPlugin.Initialize(2);
            var entity = Entity();
            var old = Move(entity, 10).With(Manual).Play();
            var oldWait = old.WaitAsync(TestContext.Current.CancellationToken);
            var next = Move(entity, 20).With(Manual).Play();
            Assert.True(old.IsActive);
            TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.Replaced, oldWait.Outcome());
            old.Kill();
            Assert.True(next.IsActive);
            next.Pause();
            using var cancellation = new CancellationTokenSource();
            var wait = next.WaitAsync(cancellation.Token);
            cancellation.Cancel();
            TweenPlugin.Advance(0);
            Assert.True(wait.IsCompletedSuccessfully);
            Assert.Equal(TweenOutcome.Canceled, wait.Outcome());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void ResetSettlesWaitersAndRejectsCreationUntilTerminationDeliveryEnds()
    {
        WithWorld(() =>
        {
            var entity = Entity();
            int completions = 0;
            var old = Move(entity, 10)
                .With(Manual)
                .Play()
                .OnComplete(() => completions++)
                .OnTerminated(_ => Assert.Throws<TweenException>(() => Move(entity, 20).With(Manual).Play()));
            var wait = old.WaitAsync(TestContext.Current.CancellationToken);
            var report = TweenPlugin.Reset();
            Assert.Empty(report.Failures);
            Assert.Equal(TweenOutcome.SessionReset, wait.Outcome());
            var fresh = Move(entity, 20).With(Manual).Play().OnComplete(() => completions++);
            Assert.True(fresh.IsActive);
            TweenPlugin.Advance(1);
            Assert.Equal(1, completions);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void NamedBindingsAndFailedPlayHaveExplicitOwnership()
    {
        WithWorld(() =>
        {
            var entity = Entity();
            var target = TweenTarget<Vector3>.Named("actor");
            var clip = TweenClip.To(target, Vector3.One, 1).Append(TweenClip.Callback("done")).With(Manual);
            Assert.Throws<TweenException>(() => clip.Play());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            int calls = 0;
            var bindings = new TweenBindings()
                .BindTarget("actor", TweenTargets.LocalPosition3D(entity))
                .BindCallback("done", () => calls++);
            clip.Play(bindings);
            TweenPlugin.Advance(1);
            Assert.Equal(1, X(entity));
            Assert.Equal(1, calls);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void PlayExitSettlesWaitersWithoutCallingUserObservers()
    {
        WithWorld(() =>
        {
            var entity = Entity();
            int calls = 0;
            var handle = Move(entity, 10).With(Manual).Play().OnComplete(() => calls++).OnTerminated(_ => calls++);
            var wait = handle.WaitAsync(TestContext.Current.CancellationToken);
            TweenCallbackRegistry.ResetForPlayExit();
            Assert.True(wait.IsCompletedSuccessfully);
            Assert.Equal(TweenOutcome.SessionReset, wait.Outcome());
            Assert.Equal(TweenOutcome.SessionReset, wait.Outcome());
            TweenPlugin.Advance(1);
            Assert.Equal(0, X(entity));
            Assert.Equal(0, calls);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void WorldTargetsUseCurrentParentsAndShareOwnershipWithLocalTargets()
    {
        WithWorld(() =>
        {
            var parent = Entity();
            var child = Entity();
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_entity_set_parent(child.Inner, parent.Inner));
            var world = TweenClip
                .To(TweenTargets.WorldPosition3D(child), Vector3.UnitX * 10, 1, Manual with { Delay = 0.5 })
                .Play();
            var worldWait = world.WaitAsync(TestContext.Current.CancellationToken);
            Move(parent, 10).With(Manual).Play();
            TweenPlugin.Advance(0.75);
            Assert.Equal(-1.25f, X(child), 4);
            var local = Move(child, 3).With(Manual).Play();
            TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.Replaced, worldWait.Outcome());
            local.Complete();
            TweenPlugin.DrainCompletions();
            Assert.Equal(3, X(child));
        });
    }

    [Fact]
    public void CompleteFinishesInfiniteLegsAndFrozenChildren()
    {
        WithWorld(() =>
        {
            var entity = Entity();
            int markers = 0,
                completions = 0;
            var infinite = Move(entity, 10)
                .Append(TweenClip.Callback(() => markers++))
                .With(Manual with { Repeat = TweenRepeat.Forever(TweenCycleMode.Yoyo) })
                .Play()
                .OnComplete(() => completions++);
            var infiniteWait = infinite.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(1.25);
            Assert.True(double.IsPositiveInfinity(infinite.GetSnapshot()!.Value.Duration));
            infinite.Complete();
            TweenPlugin.DrainCompletions();
            Assert.Equal(0, X(entity));
            Assert.Equal(2ul, infiniteWait.Settled().CompletedCycles);
            Assert.Equal(1, completions);
            Assert.Equal(1, markers);
            Move(entity, 10)
                .Append(Move(entity, 20).With(new TweenSettings { TimeScale = 0 }))
                .With(Manual)
                .Play()
                .Complete();
            Assert.Equal(20, X(entity));
            Assert.Throws<TweenException>(() =>
                TweenClip.Delay(double.MaxValue).With(new TweenSettings { Repeat = TweenRepeat.Restart(2) })
            );
        });
    }

    private static TweenClip Move(EntityRef entity, float x) =>
        TweenClip.To(TweenTargets.LocalPosition3D(entity), Vector3.UnitX * x, 1);

    private static EntityRef Entity() => new(NativeMethods.acacia_node_create_with_dimension(2));

    private static float X(EntityRef entity) => new Transform3D(entity).LocalPosition.X;

    private static void WithWorld(Action test)
    {
        if (!NativeFfiFixture.IsAvailable("tween timeline", "acacia_tween_clip_play", "acacia_test_world_install"))
            return;
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            test();
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}

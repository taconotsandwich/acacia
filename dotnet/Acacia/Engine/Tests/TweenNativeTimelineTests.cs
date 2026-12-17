using System.Numerics;
using System.Runtime.CompilerServices;
using Acacia.Engine.Curves;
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

    [Fact]
    public void AxisAndUniformTargetsPreserveValuesAndShareFieldOwnership()
    {
        WithWorld(() =>
        {
            var entity = Entity();
            var source = TweenTargets.LocalScale3D(entity);
            var x = TweenClip.To(TweenTargets.Axis(source, TweenAxis.X), 3f, 1, Manual).Play();
            var xWait = x.WaitAsync(TestContext.Current.CancellationToken);
            var y = TweenClip.To(TweenTargets.Axis(source, TweenAxis.Y), 5f, 1, Manual).Play();
            var yWait = y.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(0.5);
            Assert.Equal(new Vector3(2, 3, 1), new Transform3D(entity).LocalScale);
            Assert.True(x.IsActive && y.IsActive);
            var uniform = TweenClip.To(TweenTargets.UniformScale3D(entity), 4f, 1, Manual).Play();
            TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.Replaced, xWait.Outcome());
            Assert.Equal(TweenOutcome.Replaced, yWait.Outcome());
            TweenPlugin.Advance(0.5);
            Assert.Equal(new Vector3(3), new Transform3D(entity).LocalScale);
            uniform.Complete();
            Assert.Equal(new Vector3(4), new Transform3D(entity).LocalScale);
            var named = TweenTargets.Axis(TweenTarget<Vector3>.Named("position"), TweenAxis.Z);
            TweenClip
                .To(named, 8f, 1, Manual)
                .Play(new TweenBindings().BindTarget("position", TweenTargets.LocalPosition3D(entity)));
            TweenPlugin.Advance(0.5);
            Assert.Equal(new Vector3(0, 0, 4), new Transform3D(entity).LocalPosition);
            Assert.Throws<TweenException>(() => TweenTargets.Axis(TweenTarget<Vector2>.Named("two"), TweenAxis.Z));
        });
    }

    [Fact]
    public void WorldAxesUseRotatedParentsAndConservativeLocalOwnership()
    {
        WithWorld(() =>
        {
            var parent = Entity();
            var child = Entity();
            new Transform3D(parent).LocalRotation = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 2);
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_entity_set_parent(child.Inner, parent.Inner));
            var source = TweenTargets.WorldPosition3D(child);
            var x = TweenClip.To(TweenTargets.Axis(source, TweenAxis.X), 10f, 1, Manual).Play();
            var y = TweenClip.To(TweenTargets.Axis(source, TweenAxis.Y), 20f, 1, Manual).Play();
            TweenPlugin.Advance(0.5);
            Assert.True(Vector3.Distance(new Vector3(10, -5, 0), new Transform3D(child).LocalPosition) < 0.0001f);
            Assert.True(x.IsActive && y.IsActive);
            TweenClip.To(TweenTargets.Axis(TweenTargets.LocalPosition3D(child), TweenAxis.Y), 1f, 1, Manual).Play();
            TweenPlugin.Advance(0);
            Assert.False(x.IsActive || y.IsActive);
        });
    }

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

    [Fact]
    public void SilentSeekKeepsPlaybackActiveAndDoesNotRearmDeliveredMarkers()
    {
        WithWorld(() =>
        {
            var entity = Entity();
            int markers = 0,
                completions = 0;
            var handle = TweenClip
                .To(TweenTargets.LocalPosition3D(entity), Vector3.UnitX * 20, 2)
                .Insert(0.5, TweenClip.Callback(() => markers++))
                .With(Manual)
                .Play()
                .OnComplete(() => completions++);
            TweenPlugin.Advance(0.75);
            Assert.Equal(1, markers);
            handle.Seek(0.25);
            Assert.Equal(2.5f, X(entity));
            TweenPlugin.Advance(0.5);
            Assert.Equal(1, markers);
            handle.Pause();
            handle.SetProgress(1);
            Assert.Equal(20, X(entity));
            Assert.True(handle.IsActive);
            TweenPlugin.DrainCompletions();
            Assert.Equal(0, completions);
            handle.Seek(0);
            handle.Complete();
            TweenPlugin.DrainCompletions();
            Assert.Equal(1, markers);
            Assert.Equal(1, completions);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void DroppedMaterializedPrefixesReleaseFlattenedPlacementStorage(bool prepare)
    {
        WithWorld(() =>
        {
            var (clip, caches) = MaterializeGrowingPrefixes(prepare);
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
            int retainedEntries = 0;
            foreach (var cache in caches)
                if (cache.TryGetTarget(out var entries))
                    retainedEntries += entries.Length;
            Assert.Equal(4096, retainedEntries);
            Assert.Equal(4096, clip.Children.Length);
            GC.KeepAlive(clip);
        });
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static (TweenClip, List<WeakReference<TweenClip.Placement[]>>) MaterializeGrowingPrefixes(bool prepare)
    {
        var clip = TweenClip.Sequence();
        var child = TweenClip.Delay(1);
        var caches = new List<WeakReference<TweenClip.Placement[]>>();
        for (int count = 1; count <= 4096; count++)
        {
            clip = clip.Append(child);
            if (count % 32 != 0)
                continue;
            if (prepare)
                _ = clip.Prepared;
            else
                _ = clip.Serialize();
            if (count > 32)
                caches.Add(new(clip.Children));
        }
        return (clip, caches);
    }

    [Fact]
    public void CompositionPrefixesAndBuilderSnapshotsRemainImmutable()
    {
        WithWorld(() =>
        {
            var clip = TweenClip.Sequence();
            using var builder = TweenSequence.Create();
            var prefixes = new List<(TweenClip Clip, byte[] Bytes)>();
            var calls = new List<int>();
            var bindings = new TweenBindings();
            for (int i = 0; i < 129; i++)
            {
                int index = i;
                string name = $"marker{i}";
                var child = TweenClip.Callback(name);
                clip = clip.Insert(i % 2, child);
                builder.Insert(i % 2, child);
                bindings.BindCallback(name, () => calls.Add(index));
                if (i is 30 or 31 or 32 or 63 or 64)
                {
                    prefixes.Add((clip, clip.Serialize()));
                    var snapshot = builder.ToClip();
                    prefixes.Add((snapshot, snapshot.Serialize()));
                }
            }
            foreach (var (prefix, bytes) in prefixes)
                Assert.Equal(bytes, prefix.Serialize());
            byte[] encoded = clip.Serialize();
            Assert.Equal(encoded, builder.ToClip().Serialize());
            var decoded = TweenClip.Deserialize(encoded);
            Assert.Equal(encoded, decoded.Serialize());
            foreach (var candidate in new[] { clip, decoded, builder.ToClip() })
            {
                calls.Clear();
                candidate.Play(bindings).Complete();
                Assert.Empty(TweenPlugin.DrainCallbacks().Failures);
                Assert.Equal(
                    Enumerable
                        .Range(0, 129)
                        .Where(i => i % 2 == 0)
                        .Concat(Enumerable.Range(0, 129).Where(i => i % 2 != 0)),
                    calls
                );
            }
        });
    }

    [Fact]
    public void SequenceFacadeSchedulesRealChildrenAndIntervals()
    {
        WithWorld(() =>
        {
            var a = Entity();
            var b = Entity();
            using var sequence = TweenSequence
                .Create()
                .Append(Move(a, 10))
                .AppendInterval(0.5)
                .AppendInterval(0.5)
                .Append(Move(b, 20))
                .With(Manual);
            TweenPlugin.Advance(1);
            Assert.Equal(0, X(a));
            Assert.Equal(0, X(b));
            var handle = sequence.Play();
            TweenPlugin.Advance(0.5);
            Assert.Equal(5, X(a));
            Assert.Equal(0, X(b));
            TweenPlugin.Advance(1);
            Assert.Equal(10, X(a));
            Assert.Equal(0, X(b));
            TweenPlugin.Advance(1);
            Assert.Equal(10, X(b));
            Assert.True(handle.IsActive);
            TweenPlugin.Advance(0.5);
            Assert.Equal(20, X(b));
            Assert.False(handle.IsActive);
        });
    }

    [Fact]
    public void SequenceFacadeSupportsOverlapInsertionNestingAndReusableClips()
    {
        WithWorld(() =>
        {
            var a = Entity();
            var b = Entity();
            var c = Entity();
            int callbacks = 0;
            using var inner = TweenSequence.Create().Append(Move(a, 10)).Join(Move(b, 20));
            using var sequence = TweenSequence
                .Create()
                .Append(inner.ToClip())
                .Insert(0.5, Move(c, 30))
                .InsertCallback(0.75, () => callbacks++)
                .With(Manual);
            var handle = sequence.Play();
            TweenPlugin.Advance(0.75);
            Assert.Equal(7.5f, X(a));
            Assert.Equal(15, X(b));
            Assert.Equal(7.5f, X(c));
            Assert.Equal(1, callbacks);
            handle.Complete();
            TweenPlugin.DrainCompletions();
            var replay = sequence.Play();
            Assert.NotEqual(handle, replay);
            Assert.Throws<TweenException>(() => sequence.AppendInterval(1));
            Assert.Throws<TweenException>(() => sequence.Play());
        });
    }

    [Fact]
    public void SequenceFacadeWaitsExposeKillCancellationAndResetOutcomes()
    {
        WithWorld(() =>
        {
            using var sequence = TweenSequence.Create().AppendInterval(10).With(Manual);
            var wait = sequence.PlayAsync(TestContext.Current.CancellationToken);
            sequence.Kill();
            TweenPlugin.DrainCompletions();
            Assert.Equal(TweenOutcome.Killed, wait.Outcome());
            using var token = new CancellationTokenSource();
            wait = sequence.PlayAsync(token.Token);
            token.Cancel();
            TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.Canceled, wait.Outcome());
            wait = sequence.PlayAsync(TestContext.Current.CancellationToken);
            TweenCallbackRegistry.ResetForPlayExit();
            Assert.True(wait.IsCompletedSuccessfully);
            Assert.Equal(TweenOutcome.SessionReset, wait.Outcome());
            TweenPlugin.Advance(0);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void EmptySequenceAndDisposalFollowTheSharedLifecycle()
    {
        WithWorld(() =>
        {
            var sequence = TweenSequence.Create().With(Manual);
            Assert.Throws<ArgumentNullException>(() => sequence.Append(null!));
            Assert.Throws<TweenException>(() => sequence.AppendInterval(double.NaN));
            var wait = sequence.PlayAsync(TestContext.Current.CancellationToken);
            Assert.False(wait.IsCompleted);
            TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.Completed, wait.Outcome());
            var replay = sequence.Play();
            var replayWait = replay.WaitAsync(TestContext.Current.CancellationToken);
            sequence.Dispose();
            TweenPlugin.DrainCompletions();
            Assert.Equal(TweenOutcome.Killed, replayWait.Outcome());
            Assert.Throws<ObjectDisposedException>(() => sequence.Play());
        });
    }
}

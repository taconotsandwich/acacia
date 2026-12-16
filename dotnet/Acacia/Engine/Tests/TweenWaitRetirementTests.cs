using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenWaitRetirementTests
{
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    [StructLayout(LayoutKind.Sequential)]
    private struct Scalar
    {
        public float Value;
    }

    [Theory]
    [InlineData(TweenOutcome.Completed)]
    [InlineData(TweenOutcome.Killed)]
    [InlineData(TweenOutcome.Canceled)]
    [InlineData(TweenOutcome.Replaced)]
    [InlineData(TweenOutcome.TargetDestroyed)]
    [InlineData(TweenOutcome.BindingInvalidated)]
    [InlineData(TweenOutcome.SessionReset)]
    [InlineData(TweenOutcome.ConflictRejected)]
    public unsafe void EveryOutcomeSettlesWaitsAndReleasesTokensBeforeUserCallbacks(TweenOutcome outcome)
    {
        WithWorld(() =>
        {
            uint component = NativeTestFixtures.acacia_test_world_register_component(4, 4);
            Ecs.RegisterComponentTypeId<Scalar>((UIntPtr)component);
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            Scalar scalar = default;
            Assert.Equal(
                StatusCode.Ok,
                NativeMethods.acacia_entity_add_component(
                    entity.Inner,
                    new ComponentTypeId { Id = (UIntPtr)component },
                    (IntPtr)(&scalar),
                    (UIntPtr)4
                )
            );
            var binding = TweenBinding<float>.Resolve(component, nameof(Scalar.Value));
            var clip = TweenClip.To(TweenTargets.Component(entity, binding), 1, 1, Manual);
            if (outcome == TweenOutcome.ConflictRejected)
            {
                clip.Play();
                TweenPlugin.AdvanceManual(0);
            }
            var handle = clip.With(
                    Manual with
                    {
                        Conflict =
                            outcome == TweenOutcome.ConflictRejected
                                ? TweenConflictPolicy.Reject
                                : TweenConflictPolicy.Replace,
                    }
                )
                .Play();
            int completed = 0,
                terminated = 0;
            handle.OnComplete(() => completed++).OnTerminated(_ => terminated++);
            var (pending, tokenSource) = AttachWait(handle);
            Assert.False(pending.IsCompleted);
            switch (outcome)
            {
                case TweenOutcome.Completed:
                    handle.Complete();
                    break;
                case TweenOutcome.Killed:
                    handle.Kill();
                    break;
                case TweenOutcome.Canceled:
                    handle.Pause();
                    Cancel(tokenSource);
                    TweenPlugin.AdvanceManual(0);
                    break;
                case TweenOutcome.Replaced:
                    TweenPlugin.AdvanceManual(0);
                    clip.Play();
                    TweenPlugin.AdvanceManual(0);
                    break;
                case TweenOutcome.TargetDestroyed:
                    handle.Pause();
                    Assert.Equal(StatusCode.Ok, NativeMethods.acacia_node_destroy(entity.Inner));
                    TweenPlugin.AdvanceManual(0);
                    break;
                case TweenOutcome.BindingInvalidated:
                    handle.Pause();
                    Assert.Equal(
                        StatusCode.Ok,
                        NativeMethods.acacia_entity_remove_component(
                            entity.Inner,
                            new ComponentTypeId { Id = (UIntPtr)component }
                        )
                    );
                    TweenPlugin.AdvanceManual(0);
                    break;
                case TweenOutcome.SessionReset:
                    byte started = 0;
                    Assert.Equal(StatusCode.Ok, NativeMethods.acacia_tween_reset_begin((IntPtr)(&started)));
                    Assert.Equal((byte)1, started);
                    Assert.Equal(StatusCode.Ok, NativeMethods.acacia_tween_reset_end());
                    break;
                case TweenOutcome.ConflictRejected:
                    TweenPlugin.AdvanceManual(0);
                    break;
            }
            Assert.True(pending.IsCompletedSuccessfully);
            Assert.Equal(outcome, pending.Outcome());
            Assert.Equal(0, completed);
            Assert.Equal(0, terminated);
            Assert.True(TweenPlugin.GetStatistics().PendingNotifications > 0);
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
            Assert.False(tokenSource.IsAlive);
            Assert.Empty(TweenPlugin.DrainCallbacks().Failures);
            Assert.Equal(outcome == TweenOutcome.Completed ? 1 : 0, completed);
            Assert.Equal(1, terminated);
            Assert.Null(handle.WaitAsync(TestContext.Current.CancellationToken).Result);
            Assert.Equal(0u, TweenPlugin.DrainCallbacks().Invoked);
        });
    }

    [Fact]
    public void RejectedManualAdvanceStillSettlesCanceledWaitWithoutDispatch()
    {
        WithWorld(() =>
        {
            var blocker = TweenClip
                .Delay(0.125)
                .Append(TweenClip.Callback(() => throw new Exception("marker")))
                .With(Manual with { Repeat = TweenRepeat.Restart(16) })
                .Play();
            var before = blocker.GetSnapshot();
            int calls = 0;
            var handle = TweenClip.Delay(10).With(Manual).Play().OnTerminated(_ => calls++);
            using var cancellation = new CancellationTokenSource();
            var pending = handle.WaitAsync(cancellation.Token);
            handle.Pause();
            cancellation.Cancel();
            Assert.Equal(
                TweenError.CapacityExceeded,
                Assert.Throws<TweenException>(() => TweenPlugin.AdvanceManual(2)).Error
            );
            Assert.True(pending.IsCompletedSuccessfully);
            Assert.Equal(TweenOutcome.Canceled, pending.Outcome());
            Assert.Equal(before, blocker.GetSnapshot());
            Assert.Equal(0, calls);
            Assert.Empty(TweenPlugin.DrainCallbacks().Failures);
            Assert.Equal(1, calls);
        });
    }

    [Fact]
    public async Task NativeWorldDestructionSettlesWaitWithoutAnyManagedDrain()
    {
        if (!Available())
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            int calls = 0;
            var handle = TweenClip.Delay(10).Play().OnTerminated(_ => calls++);
            var (pending, source) = AttachWait(handle);
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
            world = 0;
            Assert.True(pending.IsCompletedSuccessfully);
            var result = (await pending)!.Value;
            Assert.Equal(TweenOutcome.SessionReset, result.Outcome);
            Assert.Equal(0, calls);
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
            Assert.False(source.IsAlive);
            Assert.Equal(handle.Id, result.Id);
        }
        finally
        {
            TweenCallbackRegistry.ResetForPlayExit();
            if (world != 0)
                NativeTestFixtures.acacia_test_world_uninstall(world);
        }
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void Cancel(WeakReference source) => ((CancellationTokenSource)source.Target!).Cancel();

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ForceRetirementRacingAdvancementOrCompletionPreservesOneResult(bool complete)
    {
        WithWorld(() =>
        {
            for (int iteration = 0; iteration < 64; iteration++)
            {
                var handle = TweenClip.Delay(1).With(Manual).Play();
                int completed = 0;
                var terminated = new List<TweenResult>();
                handle.OnComplete(() => completed++).OnTerminated(terminated.Add);
                Assert.True(TweenCallbackRegistry.TryGet(TweenCallbackRegistry.LastIssued, false, out var entry));
                var lease = entry.Playback!.Lease;
                var pending = handle.WaitAsync(TestContext.Current.CancellationToken);
                Assert.False(pending.IsCompleted);
                using var start = new Barrier(2);
                Exception? retirementError = null;
                var retirement = new Thread(() =>
                {
                    start.SignalAndWait();
                    try
                    {
                        lease.Control(8);
                    }
                    catch (Exception error)
                    {
                        retirementError = error;
                    }
                });
                retirement.Start();
                start.SignalAndWait();
                try
                {
                    if (complete)
                        handle.Complete();
                    else
                        TweenPlugin.AdvanceManual(1);
                }
                finally
                {
                    retirement.Join();
                }
                Assert.Null(retirementError);
                Assert.True(pending.IsCompletedSuccessfully);
                var result = pending.Settled();
                Assert.Contains(result.Outcome, new[] { TweenOutcome.Completed, TweenOutcome.SessionReset });
                Assert.False(handle.IsActive);
                Assert.Empty(terminated);
                Assert.Equal(0, completed);

                TweenPlugin.AdvanceManual(0);
                Assert.Empty(TweenPlugin.DrainCallbacks().Failures);
                Assert.Equal(result, Assert.Single(terminated));
                Assert.Equal(result.Outcome == TweenOutcome.Completed ? 1 : 0, completed);
                Assert.Equal(0u, TweenPlugin.GetStatistics().LiveTweens);
                Assert.Equal(0u, TweenPlugin.GetStatistics().ReservedCallbacks);
                Assert.Equal(0u, TweenPlugin.GetStatistics().PendingNotifications);
                Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            }
        });
    }

    [Fact]
    public void CompletedTaskDoesNotRetainTheRetiredBridgeContext()
    {
        WithWorld(() =>
        {
            var (playback, pending) = CompleteAndForget();
            Assert.True(pending.IsCompletedSuccessfully);
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
            Assert.False(playback.IsAlive);
            Assert.Equal(TweenOutcome.Completed, pending.Result!.Value.Outcome);
        });
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static (WeakReference, Task<TweenResult?>) CompleteAndForget()
    {
        var handle = TweenClip.Delay(1).Play();
        var pending = handle.WaitAsync(TestContext.Current.CancellationToken).AsTask();
        Assert.True(TweenCallbackRegistry.TryGet(TweenCallbackRegistry.LastIssued, false, out var entry));
        var playback = new WeakReference(entry.Playback!);
        handle.Complete();
        TweenPlugin.DrainCallbacks();
        return (playback, pending);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static (ValueTask<TweenResult?>, WeakReference) AttachWait(TweenHandle handle)
    {
        var source = new CancellationTokenSource();
        return (handle.WaitAsync(source.Token), new WeakReference(source));
    }

    private static bool Available() =>
        NativeFfiFixture.IsAvailable("tween retirement waits", "acacia_tween_lease_wait", "acacia_test_world_install");

    private static void WithWorld(Action action)
    {
        if (!Available())
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            TweenPlugin.Initialize(new TweenCapacity(4, 4, 32, 16, 8));
            action();
        }
        finally
        {
            TweenPlugin.Reset();
            TweenCallbackRegistry.Clear();
            NativeTestFixtures.acacia_test_world_uninstall(world);
        }
    }
}

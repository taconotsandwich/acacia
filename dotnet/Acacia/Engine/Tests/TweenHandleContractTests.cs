using System.Numerics;
using System.Runtime.ExceptionServices;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenHandleContractTests
{
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    [Fact]
    public void RetiredHandleReportsNothingAndIgnoresControls()
    {
        WithWorld(() =>
        {
            var handle = TweenClip.Delay(1).With(Manual).Play();
            Assert.True(handle.IsActive);
            Assert.Equal(handle.Id, handle.GetSnapshot()!.Value.Id);
            handle.Kill();
            Assert.False(handle.IsActive);
            Assert.Null(handle.GetSnapshot());
            handle.Pause();
            handle.Resume();
            handle.Kill();
            handle.Cancel();
            handle.Complete();
            handle.Seek(0.5);
            handle.SetProgress(0.5);
            handle.SetTimeScale(2);
        });
    }

    [Fact]
    public void ObserversAndWaitsRegisteredAfterRetirementReceiveNothing()
    {
        WithWorld(() =>
        {
            var handle = TweenClip.Delay(1).With(Manual).Play();
            handle.Complete();
            int calls = 0;
            handle.OnComplete(() => calls++).OnTerminated(_ => calls++);
            var wait = handle.WaitAsync(TestContext.Current.CancellationToken);
            Assert.True(wait.IsCompletedSuccessfully);
            Assert.Null(wait.Result);
            Assert.Empty(TweenPlugin.DrainCallbacks().Failures);
            Assert.Equal(0, calls);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            Assert.Equal(0u, TweenPlugin.GetStatistics().ReservedCallbacks);
        });
    }

    [Fact]
    public void UnobservedPlaybackRegistersAndQueuesNothing()
    {
        WithWorld(() =>
        {
            var handle = TweenClip.Delay(1).With(Manual).Play();
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            handle.Kill();
            Assert.Equal(0u, TweenPlugin.GetStatistics().PendingNotifications);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void ObservationCreatesOneManagedObserverAndDeliveryReleasesIt()
    {
        WithWorld(() =>
        {
            var handle = TweenClip.Delay(1).With(Manual).Play();
            handle.OnComplete(() => { }).OnTerminated(_ => { });
            var wait = handle.WaitAsync(TestContext.Current.CancellationToken);
            Assert.Equal(1, TweenCallbackRegistry.LiveCount);
            Assert.Equal(1, TweenCallbackRegistry.ObservedCount);
            handle.Complete();
            Assert.Equal(TweenOutcome.Completed, wait.Outcome());
            Assert.Empty(TweenPlugin.DrainCallbacks().Failures);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            Assert.Equal(0, TweenCallbackRegistry.ObservedCount);
        });
    }

    [Fact]
    public void ResetReleasesManagedObservers()
    {
        WithWorld(() =>
        {
            var handle = TweenClip.Delay(1).With(Manual).Play();
            var wait = handle.WaitAsync(TestContext.Current.CancellationToken);
            Assert.Equal(1, TweenCallbackRegistry.ObservedCount);
            TweenPlugin.Reset();
            Assert.Equal(TweenOutcome.SessionReset, wait.Outcome());
            Assert.Equal(0, TweenCallbackRegistry.ObservedCount);
            Assert.False(handle.IsActive);
        });
    }

    [Fact]
    public void StaleHandleCannotReachThePlaybackReusingItsSlot()
    {
        WithWorld(
            () =>
            {
                var old = TweenClip.Delay(1).With(Manual).Play();
                old.Kill();
                TweenPlugin.DrainCallbacks();
                var next = TweenClip.Delay(1).With(Manual).Play();
                Assert.NotEqual(old, next);
                old.Pause();
                old.Kill();
                old.Seek(0.5);
                Assert.False(old.IsActive);
                Assert.Null(old.GetSnapshot());
                Assert.True(next.IsActive);
                var snapshot = next.GetSnapshot()!.Value;
                Assert.Equal(0, snapshot.Elapsed);
                Assert.NotEqual(TweenPlaybackState.Paused, snapshot.State);
            },
            capacity: 1
        );
    }

    [Fact]
    public void WorldBoundCallsThrowOnAThreadWithoutTheWorld()
    {
        WithWorld(() =>
        {
            var handle = TweenClip.Delay(1).With(Manual).Play();
            OnFreshThread(() =>
            {
                Assert.ThrowsAny<InvalidOperationException>(() => _ = handle.IsActive);
                Assert.ThrowsAny<InvalidOperationException>(() => handle.GetSnapshot());
                Assert.ThrowsAny<InvalidOperationException>(() => handle.OnComplete(() => { }));
                Assert.ThrowsAny<InvalidOperationException>(() => handle.OnTerminated(_ => { }));
                Assert.ThrowsAny<InvalidOperationException>(() =>
                    handle.WaitAsync(TestContext.Current.CancellationToken)
                );
                Assert.ThrowsAny<InvalidOperationException>(() => handle.Pause());
            });
            Assert.True(handle.IsActive);
            Assert.Equal(0, TweenCallbackRegistry.ObservedCount);
        });
    }

    [Fact]
    public void ObservedPlaybackCancelsFromAThreadWithoutTheWorld()
    {
        WithWorld(() =>
        {
            var handle = TweenClip.Delay(1).With(Manual).Play();
            using var source = new CancellationTokenSource();
            var wait = handle.WaitAsync(source.Token);
            OnFreshThread(source.Cancel);
            TweenPlugin.AdvanceManual(0);
            Assert.Equal(TweenOutcome.Canceled, wait.Outcome());
        });
    }

    [Fact]
    public void ReplayingAStoredClipUnobservedAllocatesNoManagedMemory()
    {
        WithWorld(
            () =>
            {
                var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
                var clip = TweenClip.To(TweenTargets.LocalPosition3D(entity), Vector3.One, 1).With(Manual);
                for (int i = 0; i < 64; i++)
                    clip.Play().Kill();
                long bytes = 0;
                for (int i = 0; i < 64; i++)
                {
                    long before = GC.GetAllocatedBytesForCurrentThread();
                    var handle = clip.Play();
                    bytes += GC.GetAllocatedBytesForCurrentThread() - before;
                    handle.Kill();
                }
                Assert.Equal(0, bytes);
            },
            capacity: 4
        );
    }

    // A pooled thread can still hold a world pointer an earlier test left behind.
    private static void OnFreshThread(Action action)
    {
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                action();
            }
            catch (Exception error)
            {
                failure = error;
            }
        });
        thread.Start();
        thread.Join();
        if (failure is not null)
            ExceptionDispatchInfo.Capture(failure).Throw();
    }

    private static void WithWorld(Action action, int capacity = 8)
    {
        if (
            !NativeFfiFixture.IsAvailable("tween handles", "acacia_tween_playback_observe", "acacia_test_world_install")
        )
            return;
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            TweenPlugin.Initialize(capacity);
            action();
        }
        finally
        {
            TweenPlugin.Reset();
            TweenCallbackRegistry.Clear();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}

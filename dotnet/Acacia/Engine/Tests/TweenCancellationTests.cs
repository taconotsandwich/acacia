using System.Runtime.CompilerServices;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenCancellationTests
{
    [Fact]
    public void RepeatedWaitsReuseTokenRegistrationAndAnyAttachedTokenCancelsPlayback()
    {
        WithWorld(() =>
        {
            var handle = TweenClip.Delay(10).Play();
            using var first = new CancellationTokenSource();
            using var second = new CancellationTokenSource();
            var pending = handle.WaitAsync(first.Token);
            for (int i = 0; i < 256; i++) _ = handle.WaitAsync(first.Token);
            long before = GC.GetAllocatedBytesForCurrentThread();
            for (int i = 0; i < 4096; i++) _ = handle.WaitAsync(first.Token);
            long allocated = GC.GetAllocatedBytesForCurrentThread() - before;
            Assert.Equal(0, allocated);
            Assert.Same(pending.AsTask(), handle.WaitAsync(first.Token).AsTask());
            _ = handle.WaitAsync(second.Token);
            handle.Pause();
            second.Cancel();
            TweenPlugin.Advance(0);
            Assert.True(pending.IsCompletedSuccessfully);
            Assert.Equal(TweenOutcome.Canceled, pending.Result.Outcome);
            Assert.Equal(default, TweenPlugin.GetStatistics());
            first.Cancel();
            Assert.Equal(TweenOutcome.Canceled, handle.GetSnapshot()!.Value.Result!.Value.Outcome);
        });
    }

    [Fact]
    public void RetirementReleasesTokensEvenWhenTheHandleRemainsRetained()
    {
        WithWorld(() =>
        {
            var handle = TweenClip.Delay(10).Play();
            var tokenSource = AttachAbandonedWait(handle);
            GC.Collect(); GC.WaitForPendingFinalizers(); GC.Collect();
            Assert.True(tokenSource.IsAlive);
            handle.Kill();
            TweenPlugin.DrainCallbacks();
            GC.Collect(); GC.WaitForPendingFinalizers(); GC.Collect();
            Assert.False(tokenSource.IsAlive);
            Assert.Equal(TweenOutcome.Killed, handle.GetSnapshot()!.Value.Result!.Value.Outcome);
        });
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference AttachAbandonedWait(TweenHandle handle)
    {
        var source = new CancellationTokenSource();
        _ = handle.WaitAsync(source.Token);
        return new WeakReference(source);
    }

    private static void WithWorld(Action action)
    {
        if (!NativeFfiFixture.IsAvailable("tween cancellation", "acacia_tween_clip_play", "acacia_test_world_install")) return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try { TweenPlugin.Initialize(4); action(); }
        finally { TweenPlugin.Reset(); TweenCallbackRegistry.Clear(); NativeTestFixtures.acacia_test_world_uninstall(world); }
    }
}

using System.Runtime.CompilerServices;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class TweenNativeTimelineTests
{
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

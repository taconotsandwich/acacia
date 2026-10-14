using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class TweenNativeTimelineTests
{
    [Fact]
    public void SequenceFacadeSchedulesRealChildrenAndIntervals()
    {
        WithWorld(() =>
        {
            var a = Entity(); var b = Entity();
            using var sequence = TweenSequence.Create().Append(Move(a, 10))
                .AppendInterval(0.5).AppendInterval(0.5).Append(Move(b, 20)).With(Manual);
            TweenPlugin.Advance(1);
            Assert.Equal(0, X(a)); Assert.Equal(0, X(b));
            var handle = sequence.Play();
            TweenPlugin.Advance(0.5);
            Assert.Equal(5, X(a)); Assert.Equal(0, X(b));
            TweenPlugin.Advance(1);
            Assert.Equal(10, X(a)); Assert.Equal(0, X(b));
            TweenPlugin.Advance(1);
            Assert.Equal(10, X(b)); Assert.True(handle.IsActive);
            TweenPlugin.Advance(0.5);
            Assert.Equal(20, X(b)); Assert.False(handle.IsActive);
        });
    }

    [Fact]
    public void SequenceFacadeSupportsOverlapInsertionNestingAndReusableClips()
    {
        WithWorld(() =>
        {
            var a = Entity(); var b = Entity(); var c = Entity();
            int callbacks = 0;
            using var inner = TweenSequence.Create().Append(Move(a, 10)).Join(Move(b, 20));
            using var sequence = TweenSequence.Create().Append(inner.ToClip()).Insert(0.5, Move(c, 30))
                .InsertCallback(0.75, () => callbacks++).With(Manual);
            var handle = sequence.Play();
            TweenPlugin.Advance(0.75);
            Assert.Equal(7.5f, X(a)); Assert.Equal(15, X(b)); Assert.Equal(7.5f, X(c));
            Assert.Equal(1, callbacks);
            handle.Complete(); TweenPlugin.DrainCompletions();
            var replay = sequence.Play();
            Assert.NotEqual(handle, replay);
            Assert.Throws<InvalidOperationException>(() => sequence.AppendInterval(1));
            Assert.Throws<InvalidOperationException>(() => sequence.Play());
        });
    }

    [Fact]
    public void SequenceFacadeWaitsExposeKillCancellationAndResetOutcomes()
    {
        WithWorld(() =>
        {
            using var sequence = TweenSequence.Create().AppendInterval(10).With(Manual);
            var wait = sequence.PlayAsync(); sequence.Kill(); TweenPlugin.DrainCompletions();
            Assert.Equal(TweenOutcome.Killed, wait.Result.Outcome);
            using var token = new CancellationTokenSource();
            wait = sequence.PlayAsync(token.Token); token.Cancel(); TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.Canceled, wait.Result.Outcome);
            wait = sequence.PlayAsync(); TweenCallbackRegistry.ResetForPlayExit();
            Assert.True(wait.IsCompletedSuccessfully);
            Assert.Equal(TweenOutcome.SessionReset, wait.Result.Outcome);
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
            Assert.Throws<ArgumentOutOfRangeException>(() => sequence.AppendInterval(double.NaN));
            var wait = sequence.PlayAsync();
            Assert.False(wait.IsCompleted);
            TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.Completed, wait.Result.Outcome);
            var replay = sequence.Play(); sequence.Dispose(); TweenPlugin.DrainCompletions();
            Assert.Equal(TweenOutcome.Killed, replay.GetSnapshot()!.Value.Result!.Value.Outcome);
            Assert.Throws<ObjectDisposedException>(() => sequence.Play());
        });
    }
}

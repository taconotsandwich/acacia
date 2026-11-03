using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationPlaybackTests
{
    private static Animator3D Animator =>
        new(new EntityRef(new Entity { Bits = 0x0000000100000001UL }));

    [Fact]
    public void EnumValuesMatchTheNativeContract()
    {
        Assert.Equal(
            new byte[] { 0, 1, 2, 3, 4, 5, 6 },
            new[]
            {
                PlaybackResult.Unknown, PlaybackResult.Active, PlaybackResult.Completed,
                PlaybackResult.Interrupted, PlaybackResult.Cancelled, PlaybackResult.TargetLost,
                PlaybackResult.Rejected,
            }.Select(value => (byte)value));
        Assert.Equal(
            new byte[] { 0, 1, 2 },
            new[] { PlaybackContribution.None, PlaybackContribution.Active, PlaybackContribution.Outgoing }
                .Select(value => (byte)value));
        Assert.Equal(
            new byte[] { 0, 1 },
            new[] { PlaybackStop.BlendOut, PlaybackStop.Immediate }.Select(value => (byte)value));
        Assert.Equal(
            new byte[] { 0, 1, 2 },
            new[] { SlotReplacement.Reject, SlotReplacement.BlendOut, SlotReplacement.Cut }
                .Select(value => (byte)value));
    }

    [Fact]
    public void HandlesCompareByPlayback()
    {
        Assert.False(default(PlaybackHandle).IsValid);
        Assert.True(new PlaybackHandle(7).IsValid);
        Assert.Equal(new PlaybackHandle(7), new PlaybackHandle(7));
        Assert.NotEqual(new PlaybackHandle(7), new PlaybackHandle(8));
    }

    [Fact]
    public void APlaybackThatNeverStartedReadsUnknownAndIgnoresCleanup()
    {
        var playback = default(AnimationPlayback);

        Assert.Equal(PlaybackStatus.Unknown, playback.Status);
        Assert.Equal(PlaybackResult.Unknown, playback.Result);
        Assert.Equal(PlaybackContribution.None, playback.Contribution);
        playback.Stop();
        playback.Release();
    }

    [Fact]
    public void AnInvalidHandleReadsUnknownWithoutCrossingToNative()
    {
        Assert.Equal(PlaybackStatus.Unknown, Animator.QueryPlayback(default));
    }

    [Fact]
    public void InvalidInputsFailBeforeNativeDispatch()
    {
        var animator = Animator;
        var owner = new PlaybackOwner(3);
        var handle = new PlaybackHandle(1);
        var speed = new AnimationFloat(new AnimationParameterId(1), "speed");
        var armed = new AnimationBool(new AnimationParameterId(2), "armed");
        var combo = new AnimationInt(new AnimationParameterId(3), "combo");
        var aim = new AnimationVector3(new AnimationParameterId(4), "aim");

        Assert.Throws<ArgumentNullException>(() => animator.PlayMontage(null!, SlotReplacement.Reject));
        Assert.Throws<ArgumentException>(() => animator.StopPlayback(default));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.StopPlayback(handle, (PlaybackStop)9));
        Assert.Throws<ArgumentException>(() => animator.ReleasePlayback(default));
        Assert.Throws<ArgumentException>(() => animator.ReleaseOwner(PlaybackOwner.None));
        Assert.Throws<ArgumentException>(() => animator.JumpToMontageSection(default, MontageSection.From("Intro")));
        Assert.Throws<ArgumentException>(() => animator.Set(PlaybackOwner.None, speed, 1f));
        Assert.Throws<ArgumentException>(() => animator.Set(PlaybackOwner.None, armed, true));
        Assert.Throws<ArgumentException>(() => animator.Set(PlaybackOwner.None, combo, 1));
        Assert.Throws<ArgumentException>(() => animator.Set(PlaybackOwner.None, aim, Vector3.One));
        Assert.Throws<ArgumentException>(() => animator.Set(owner, default(AnimationFloat), 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Set(owner, speed, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Set(owner, aim, new Vector3(float.NaN, 0f, 0f)));
    }
}

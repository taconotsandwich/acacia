using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Xunit;

namespace Acacia.Engine.Tests;

public class SpritePlaybackTests
{
    private static readonly AssetRef<SpriteAnimationClipAsset> Clip = AssetRef<SpriteAnimationClipAsset>.From(
        AssetId.FromStableName("sprite-clip:run")
    );

    private static readonly PlaybackOwner Owner = new(7);

    private static SpriteAnimator Animator => new(new Entity(0x0000000100000001UL));

    private static bool NativeIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "sprite playback",
            [
                "acacia_sprite_animator_play_owned",
                "acacia_sprite_animator_seek",
                "acacia_sprite_animator_is_playing",
                "acacia_sprite_animator_time",
                "acacia_sprite_animator_progress",
                "acacia_sprite_animator_speed",
                .. AnimationNativeWorld.Exports,
            ]
        );

    [Fact]
    public void ReplacementValuesMatchTheNativeContract()
    {
        Assert.Equal(
            new byte[] { 0, 1 },
            new[] { SpriteReplacement.Interrupt, SpriteReplacement.Reject }.Select(value => (byte)value)
        );
    }

    [Fact]
    public void APlaybackThatNeverStartedReadsUnknownAndIgnoresCleanup()
    {
        var playback = default(SpritePlayback);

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
    public void InvalidInputsAreRefusedBeforeNative()
    {
        var animator = Animator;

        Assert.Throws<ArgumentException>(() =>
            animator.Play(AssetRef<SpriteAnimationClipAsset>.Empty, SpriteReplacement.Interrupt)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Play(Clip, (SpriteReplacement)9));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Play(Clip, SpriteReplacement.Interrupt, float.NaN));
        Assert.Throws<ArgumentException>(() => animator.StopPlayback(default));
        Assert.Throws<ArgumentException>(() => animator.ReleasePlayback(default));
        Assert.Throws<ArgumentException>(() => animator.ReleaseOwner(PlaybackOwner.None));
    }

    [Fact]
    public void TrackedPlaysRoundTripTheirResultsThroughNative()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        var entity = world.Spawn();
        var clip = world.SpriteClip(frames: 4, secondsPerFrame: 0.25f);
        var animator = new SpriteAnimator(entity);
        animator.Play(clip);

        var first = animator.Play(clip, SpriteReplacement.Interrupt);
        Assert.Equal(new PlaybackStatus(PlaybackResult.Active, PlaybackContribution.Active), first.Status);

        var refused = animator.Play(clip, SpriteReplacement.Reject);
        Assert.Equal(new PlaybackStatus(PlaybackResult.Rejected, PlaybackContribution.None), refused.Status);
        Assert.Equal(PlaybackResult.Active, first.Result);

        var second = animator.Play(clip, SpriteReplacement.Interrupt, speed: 2f);
        Assert.Equal(new PlaybackStatus(PlaybackResult.Interrupted, PlaybackContribution.None), first.Status);

        second.Stop();
        Assert.Equal(PlaybackResult.Cancelled, second.Result);
        second.Stop();
        Assert.Equal(PlaybackResult.Cancelled, second.Result);

        second.Release();
        Assert.Equal(PlaybackStatus.Unknown, second.Status);
    }

    [Fact]
    public void ATrackedPlayCompletesThroughTheNativeTickAndStaysReadable()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        var entity = world.Spawn();
        var clip = world.SpriteClip(frames: 4, secondsPerFrame: 0.25f);
        var animator = new SpriteAnimator(entity);
        animator.Play(clip);
        var playback = animator.Play(clip, SpriteReplacement.Interrupt, speed: 2f);

        world.Step(0.25f);
        Assert.Equal(PlaybackResult.Active, playback.Result);
        Assert.Equal(2, animator.CurrentFrame);

        world.Step(0.25f);
        Assert.Equal(new PlaybackStatus(PlaybackResult.Completed, PlaybackContribution.Active), playback.Status);
        Assert.True(animator.JustFinished);

        world.Step(0.25f);
        Assert.False(animator.JustFinished);
        Assert.Equal(PlaybackResult.Completed, playback.Result);

        var next = animator.Play(clip, SpriteReplacement.Reject);
        Assert.Equal(PlaybackResult.Active, next.Result);
        Assert.Equal(new PlaybackStatus(PlaybackResult.Completed, PlaybackContribution.None), playback.Status);
    }

    [Fact]
    public void ANonFiniteSeekIsRefusedBeforeNative()
    {
        var animator = Animator;

        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Seek(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Seek(float.PositiveInfinity));
    }

    [Fact]
    public void SeekMovesThePlayheadThatTimeAndProgressRead()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        var entity = world.Spawn();
        var clip = world.SpriteClip(frames: 4, secondsPerFrame: 0.25f);
        var animator = new SpriteAnimator(entity);
        animator.Play(clip);
        Assert.True(animator.IsPlaying);

        animator.Pause();
        Assert.False(animator.IsPlaying);
        animator.Seek(0.5f);
        Assert.Equal(0.5f, animator.Time);
        Assert.Equal(0.5f, animator.Progress);
        Assert.Equal(2, animator.CurrentFrame);

        animator.Resume();
        Assert.True(animator.IsPlaying);
        world.Step(0.25f);
        Assert.Equal(0.75f, animator.Time);
    }

    [Fact]
    public void ReleasingAnOwnerStopsAndReclaimsThroughNative()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        var entity = world.Spawn();
        var clip = world.SpriteClip(frames: 4, secondsPerFrame: 0.25f);
        var animator = new SpriteAnimator(entity);
        animator.Play(clip);
        var playback = animator.Play(clip, SpriteReplacement.Interrupt, owner: Owner);

        animator.ReleaseOwner(new PlaybackOwner(Owner.Value + 1));
        Assert.Equal(PlaybackResult.Active, playback.Result);

        animator.ReleaseOwner(Owner);
        Assert.Equal(PlaybackStatus.Unknown, playback.Status);
        world.Step(0.25f);
        Assert.Equal(0, animator.CurrentFrame);
    }

    [Fact]
    public void ATrackedPlayNeedsTheComponentAndALiveEntity()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        var entity = world.Spawn();
        var clip = world.SpriteClip(frames: 4, secondsPerFrame: 0.25f);
        var animator = new SpriteAnimator(entity);
        Assert.Throws<InvalidOperationException>(() => animator.Play(clip, SpriteReplacement.Interrupt));

        animator.Play(clip);
        var playback = animator.Play(clip, SpriteReplacement.Interrupt);
        Assert.Equal(StatusCode.Ok, NativeMethods.acacia_entity_destroy(entity));

        Assert.Equal(new PlaybackStatus(PlaybackResult.TargetLost, PlaybackContribution.None), playback.Status);
        playback.Stop();
        playback.Release();
        animator.ReleaseOwner(Owner);
        Assert.Throws<InvalidOperationException>(() => animator.Play(clip, SpriteReplacement.Interrupt));
    }

    [Fact]
    public void ClockIsolatesGameRealAndCustomClocksThroughNative()
    {
        Assert.True(NativeIsAvailable);
        using var world = new AnimationNativeWorld();
        var clip = world.SpriteClip(frames: 4, secondsPerFrame: 0.25f);

        var gameAnimator = new SpriteAnimator(world.Spawn());
        gameAnimator.Play(clip);
        Assert.Equal(ClockId.Game, gameAnimator.Clock);

        var realAnimator = new SpriteAnimator(world.Spawn());
        realAnimator.Play(clip);
        realAnimator.Clock = ClockId.Real;
        Assert.Equal(ClockId.Real, realAnimator.Clock);

        var customAnimator = new SpriteAnimator(world.Spawn());
        customAnimator.Play(clip);
        customAnimator.Clock = new ClockId("cutscene");
        Assert.Equal(new ClockId("cutscene"), customAnimator.Clock);

        Time.AddClock(new ClockId("cutscene"));
        Time.SetClockScale(new ClockId("cutscene"), 2f);
        Time.TimeScale = 0f;

        world.Step(0.25f);
        Assert.Equal(0, gameAnimator.CurrentFrame);
        Assert.Equal(1, realAnimator.CurrentFrame);
        Assert.Equal(2, customAnimator.CurrentFrame);
    }
}

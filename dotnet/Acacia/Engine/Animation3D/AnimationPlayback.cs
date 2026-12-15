#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

/// <summary>
/// One playback on an animator. The default value stands for a playback that
/// never started: it reads <see cref="PlaybackStatus.Unknown"/> and ignores stops
/// and releases.
/// </summary>
public readonly struct AnimationPlayback
{
    private readonly Animator3D? _animator;

    internal AnimationPlayback(Animator3D animator, PlaybackHandle handle)
    {
        _animator = animator;
        Handle = handle;
    }

    /// <summary>The handle this playback is queried and controlled by.</summary>
    public PlaybackHandle Handle { get; }

    /// <summary>The result and remaining contribution, read now.</summary>
    public PlaybackStatus Status => _animator?.QueryPlayback(Handle) ?? PlaybackStatus.Unknown;

    /// <summary>How this playback ended, or that it has not.</summary>
    public PlaybackResult Result => Status.Result;

    /// <summary>What this playback still adds to the pose.</summary>
    public PlaybackContribution Contribution => Status.Contribution;

    /// <summary>End this playback. One that has already ended keeps its result.</summary>
    public void Stop(PlaybackStop stop = PlaybackStop.BlendOut) => _animator?.StopPlayback(Handle, stop);

    /// <summary>Give up this handle and reclaim its result. A running playback keeps playing.</summary>
    public void Release() => _animator?.ReleasePlayback(Handle);

    /// <summary>
    /// Show <paramref name="state"/> on the update this playback's clip ends, starting
    /// <paramref name="earlyFade"/> seconds sooner. A new play on the channel cancels it.
    /// </summary>
    public AnimationPlayback Then(
        AnimationState state,
        AnimationFade fade = default,
        float earlyFade = 0f,
        AnimationSync sync = AnimationSync.None) =>
        _animator?.Then(Handle, state, fade, earlyFade, sync) ?? default;

    public static implicit operator PlaybackHandle(AnimationPlayback playback) => playback.Handle;
}

#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

/// <summary>What a montage request does when its slot is already held.</summary>
public enum SlotReplacement : byte
{
    /// <summary>The request is refused and its result reads <see cref="PlaybackResult.Rejected"/>.</summary>
    Reject = 0,
    /// <summary>The holder is interrupted and fades out under the new montage.</summary>
    BlendOut = 1,
    /// <summary>The holder is interrupted and its pose goes at once.</summary>
    Cut = 2,
}

/// <summary>A state of a playback channel node, as <see cref="AnimationPlaybackChannelBuilder.AddState"/> returned it.</summary>
public readonly record struct AnimationState(AnimationNodeId Channel, ushort Index, string Name);

/// <summary>How a played fade moves from the pose shown to its state.</summary>
public enum AnimationBlendCurve : byte
{
    Linear = 0,
    EaseIn = 1,
    EaseOut = 2,
    EaseInOut = 3,
}

/// <summary>What a play does when its state already shows.</summary>
public enum AnimationRestart : byte
{
    /// <summary>Enter it again from its start, fading from the pose it shows.</summary>
    Restart = 0,
    /// <summary>Keep its clock and take over the channel, with no fade.</summary>
    Continue = 1,
}

/// <summary>Where a played state's clips start.</summary>
public enum AnimationSync : byte
{
    None = 0,
    /// <summary>At the normalized time the state it leaves had when this update began.</summary>
    NormalizedTime = 1,
}

/// <summary>Which tag events a seek lets through.</summary>
public enum AnimationSeekEvents : byte
{
    /// <summary>None on this animator for the update the seek lands in.</summary>
    Silent = 0,
    /// <summary>Ranges fire for where the seek lands. Points it jumps over do not.</summary>
    ResolveRanges = 1,
}

/// <summary>A blend into a played state. The default cuts.</summary>
public readonly record struct AnimationFade(float Seconds, AnimationBlendCurve Curve)
{
    public static AnimationFade Fade(float seconds, AnimationBlendCurve curve = AnimationBlendCurve.Linear) =>
        new(seconds, curve);
}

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

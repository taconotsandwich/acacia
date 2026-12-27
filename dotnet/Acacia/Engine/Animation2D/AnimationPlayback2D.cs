#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// One tracked playback on an <see cref="Animator2D"/>. The default value stands
/// for a playback that never started: it reads <see cref="PlaybackStatus.Unknown"/>
/// and ignores stops, releases, and follow-on chaining.
/// </summary>
public readonly struct AnimationPlayback2D
{
    private readonly Animator2D? _animator;

    internal AnimationPlayback2D(Animator2D animator, PlaybackHandle handle)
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

    /// <summary>Whether this playback still contributes to the evaluated pose.</summary>
    public PlaybackContribution Contribution => Status.Contribution;

    /// <summary>End this playback. One that has already ended keeps its result.</summary>
    public void Stop(PlaybackStop stop = PlaybackStop.BlendOut) => _animator?.StopPlayback(Handle, stop);

    /// <summary>Give up this handle and reclaim its result. A running playback keeps playing.</summary>
    public void Release() => _animator?.ReleasePlayback(Handle);

    /// <summary>
    /// Chain <paramref name="clip"/> onto the same track after this playback finishes.
    /// </summary>
    public AnimationPlayback2D Then(AssetRef<AnimationClip2DAsset> clip, float delay = 0f) =>
        Then(clip, new TrackPlayOptions(), delay);

    /// <summary>
    /// Chain <paramref name="clip"/> onto the same track after this playback finishes.
    /// </summary>
    public AnimationPlayback2D Then(AssetRef<AnimationClip2DAsset> clip, TrackPlayOptions options, float delay = 0f) =>
        _animator?.ThenTrack(Handle, clip, options, delay) ?? default;

    /// <summary>
    /// Chain an empty fade-out onto the same track after this playback finishes.
    /// </summary>
    public AnimationPlayback2D ThenEmpty(AnimationFade fade = default, float delay = 0f) =>
        _animator?.ThenEmptyTrack(Handle, fade, delay) ?? default;

    /// <summary>
    /// Chain a 2D graph state onto the same playback channel after this playback ends.
    /// </summary>
    public AnimationPlayback2D Then(
        AnimationState state,
        AnimationFade fade = default,
        float earlyFade = 0f,
        AnimationSync sync = AnimationSync.None
    ) => _animator?.Then(Handle, state, fade, earlyFade, sync) ?? default;

    public static implicit operator PlaybackHandle(AnimationPlayback2D playback) => playback.Handle;
}

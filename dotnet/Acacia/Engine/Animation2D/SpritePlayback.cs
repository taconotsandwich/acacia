#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <summary>What a tracked sprite play does when the animator is already playing.</summary>
public enum SpriteReplacement : byte
{
    /// <summary>What runs reads <see cref="PlaybackResult.Interrupted"/> and the new clip takes over.</summary>
    Interrupt = 0,
    /// <summary>What runs carries on and the request reads <see cref="PlaybackResult.Rejected"/>.</summary>
    Reject = 1,
}

/// <summary>
/// One tracked playback on a sprite animator. The default value stands for a
/// playback that never started: it reads <see cref="PlaybackStatus.Unknown"/> and
/// ignores stops and releases.
/// </summary>
public readonly struct SpritePlayback
{
    private readonly Animator2D? _animator;

    internal SpritePlayback(Animator2D animator, PlaybackHandle handle)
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

    /// <summary>Whether the animator still shows this playback's clip.</summary>
    public PlaybackContribution Contribution => Status.Contribution;

    /// <summary>End this playback, holding the frame it reached. One that has already ended keeps its result.</summary>
    public void Stop() => _animator?.StopPlayback(Handle);

    /// <summary>Give up this handle and reclaim its result. A running playback keeps playing.</summary>
    public void Release() => _animator?.ReleasePlayback(Handle);

    public static implicit operator PlaybackHandle(SpritePlayback playback) => playback.Handle;
}

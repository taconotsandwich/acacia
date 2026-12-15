#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation2D;

public sealed partial class Animator2D
{
    /// <summary>
    /// Play <paramref name="clip"/> from its first frame and return a handle that
    /// reads how it ended, for as long as the handle is kept.
    /// </summary>
    /// <remarks>
    /// The animator issues the handle, so unlike
    /// <see cref="Play(AssetRef{SpriteAnimationClipAsset})"/> this needs the entity to
    /// have the component already. A clip whose asset is missing or failed to
    /// load reads <see cref="PlaybackResult.TargetLost"/>.
    /// </remarks>
    /// <param name="clip">The clip to play.</param>
    /// <param name="replacement">What to do when the animator is already playing.</param>
    /// <param name="speed">Playback speed multiplier, which stays on the animator afterwards.</param>
    /// <param name="owner">Who is running this playback, if anyone.</param>
    public unsafe SpritePlayback Play(
        AssetRef<SpriteAnimationClipAsset> clip,
        SpriteReplacement replacement,
        float speed = 1f,
        PlaybackOwner owner = default
    )
    {
        if (clip.IsEmpty)
            throw new ArgumentException("Clip reference is empty.", nameof(clip));
        EnumGuards.ThrowIfUndefined(replacement, nameof(replacement));
        if (!float.IsFinite(speed))
            throw new ArgumentOutOfRangeException(nameof(speed), speed, "Speed must be finite.");

        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(clip.Id.Value, new Span<byte>(idBytes, 16));
        FfiPlaybackHandle result;
        ThrowIfFailed(
            NativeMethods.acacia_animator2d_play_owned(
                Entity.Inner,
                (IntPtr)idBytes,
                speed,
                owner.Value,
                (byte)replacement,
                (nint)(&result)
            )
        );
        var playback = new PlaybackHandle(result.Id);
        if (!playback.IsValid)
            throw new InvalidOperationException("Sprite play returned an invalid handle.");
        return new SpritePlayback(this, playback);
    }

    /// <summary>
    /// Read a playback's result and remaining contribution. A target that is gone
    /// reads <see cref="PlaybackResult.TargetLost"/> instead of failing.
    /// </summary>
    public PlaybackStatus QueryPlayback(PlaybackHandle handle)
    {
        if (!handle.IsValid)
            return PlaybackStatus.Unknown;
        unsafe
        {
            FfiPlaybackStatus result;
            ThrowIfFailed(NativeMethods.acacia_animator2d_query_playback(Entity.Inner, Ffi(handle), (nint)(&result)));
            var playbackResult = (PlaybackResult)result.Result;
            var contribution = (PlaybackContribution)result.Contribution;
            EnumGuards.ThrowIfUndefined(playbackResult, nameof(PlaybackStatus.Result));
            EnumGuards.ThrowIfUndefined(contribution, nameof(PlaybackStatus.Contribution));
            return new PlaybackStatus(playbackResult, contribution);
        }
    }

    /// <summary>
    /// End a playback, whose result then reads <see cref="PlaybackResult.Cancelled"/>,
    /// holding the frame it reached. One that has already ended keeps its result.
    /// Nothing happens when the target is gone.
    /// </summary>
    public void StopPlayback(PlaybackHandle handle)
    {
        RequireHandle(handle, nameof(handle));
        ThrowIfFailed(NativeMethods.acacia_animator2d_stop_playback(Entity.Inner, Ffi(handle)));
    }

    /// <summary>
    /// Give up a handle and reclaim its result, which then reads
    /// <see cref="PlaybackResult.Unknown"/>. A running playback keeps playing.
    /// </summary>
    public void ReleasePlayback(PlaybackHandle handle)
    {
        RequireHandle(handle, nameof(handle));
        ThrowIfFailed(NativeMethods.acacia_animator2d_release_playback(Entity.Inner, Ffi(handle)));
    }

    /// <summary>An owner has exited: stop what it still plays and reclaim its results.</summary>
    public void ReleaseOwner(PlaybackOwner owner)
    {
        if (owner == PlaybackOwner.None)
            throw new ArgumentException("Playback owner is empty.", nameof(owner));
        ThrowIfFailed(NativeMethods.acacia_animator2d_release_playback_owner(Entity.Inner, owner.Value));
    }

    private static FfiPlaybackHandle Ffi(PlaybackHandle handle) => new() { Id = handle._id };

    private static void RequireHandle(PlaybackHandle handle, string argumentName)
    {
        if (!handle.IsValid)
            throw new ArgumentException("Playback handle is invalid.", argumentName);
    }
}

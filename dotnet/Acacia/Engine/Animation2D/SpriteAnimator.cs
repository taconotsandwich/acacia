using Acacia.Engine.Animation;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Controls frame-based 2D sprite animation playback on an entity.
/// </summary>
/// <remarks>
/// The native tick system advances playback every frame and the 2D render
/// feature overrides the entity's <see cref="SpriteRenderer"/> sprite at draw
/// time, so binding a clip with <see cref="Play(AssetRef{SpriteAnimationClipAsset})"/> is all a script needs to do
/// to start animation. The authored renderer sprite is not mutated.
/// </remarks>
public sealed partial class SpriteAnimator : Component2D
{
    internal SpriteAnimator(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>Return the entity's native SpriteAnimator wrapper, throwing if absent.</summary>
    public static SpriteAnimator Of(Entity entity) =>
        ComponentRegistry.TryGet<SpriteAnimator>(entity, out var animator)
            ? animator!
            : throw new InvalidOperationException("Entity does not have a SpriteAnimator component.");

    /// <summary>
    /// Bind a <see cref="SpriteAnimationClipAsset"/> and start playback from the
    /// first frame.
    /// </summary>
    /// <remarks>
    /// The clip is resolved through the world's AssetServer so the new handle
    /// participates in the catalog reference graph. Callers do not need to
    /// pre-load the clip to keep it alive; the animator holds the reference
    /// once set.
    /// </remarks>
    public unsafe void Play(AssetRef<SpriteAnimationClipAsset> clip)
    {
        if (clip.IsEmpty)
            throw new ArgumentException("Animation clip reference must not be empty.", nameof(clip));
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(clip.Id.Value, new Span<byte>(idBytes, 16));
        StatusCode status = NativeMethods.acacia_sprite_animator_play(Entity, (IntPtr)idBytes);
        ThrowIfFailed(status);
    }

    /// <summary>Pause playback. The playhead position is preserved.</summary>
    public void Pause() => ThrowIfFailed(NativeMethods.acacia_sprite_animator_pause(Entity));

    /// <summary>Resume playback from the current playhead position.</summary>
    public void Resume() => ThrowIfFailed(NativeMethods.acacia_sprite_animator_resume(Entity));

    /// <summary>Move the playhead to <paramref name="time"/> seconds.</summary>
    public void Seek(float time)
    {
        if (!float.IsFinite(time))
            throw new ArgumentOutOfRangeException(nameof(time), time, "Seek time must be finite.");
        ThrowIfFailed(NativeMethods.acacia_sprite_animator_seek(Entity, time));
    }

    /// <summary>Whether playback advances: false once paused, stopped or finished.</summary>
    public unsafe bool IsPlaying
    {
        get
        {
            byte playing = 0;
            ThrowIfFailed(NativeMethods.acacia_sprite_animator_is_playing(Entity, (IntPtr)(&playing)));
            return ReadBoolByte(playing, nameof(IsPlaying));
        }
    }

    /// <summary>The playhead position in seconds.</summary>
    public unsafe float Time
    {
        get
        {
            float time = 0f;
            ThrowIfFailed(NativeMethods.acacia_sprite_animator_time(Entity, (IntPtr)(&time)));
            return time;
        }
    }

    /// <summary>
    /// Playback progress from 0 to 1, or <c>null</c> while the bound clip has not
    /// loaded or when it has no duration.
    /// </summary>
    public unsafe float? Progress
    {
        get
        {
            float progress = -1f;
            ThrowIfFailed(NativeMethods.acacia_sprite_animator_progress(Entity, (IntPtr)(&progress)));
            if (progress < 0f)
                return null;
            if (progress > 1f)
                throw new InvalidOperationException($"SpriteAnimator progress returned invalid value {progress}.");
            return progress;
        }
    }

    /// <summary>
    /// Playback speed multiplier. <c>1.0</c> = forward normal, values below
    /// zero play in reverse, and <c>0.0</c> freezes on the current frame.
    /// </summary>
    public unsafe float Speed
    {
        get
        {
            float speed = 0f;
            ThrowIfFailed(NativeMethods.acacia_sprite_animator_speed(Entity, (IntPtr)(&speed)));
            return speed;
        }
        set
        {
            if (!float.IsFinite(value))
                throw new ArgumentOutOfRangeException(nameof(value), value, "Speed must be finite.");
            ThrowIfFailed(NativeMethods.acacia_sprite_animator_set_speed(Entity, value));
        }
    }

    /// <summary>The clock that drives this animator, <see cref="ClockId.Game"/> by default.</summary>
    public unsafe ClockId Clock
    {
        get =>
            new(
                ClockNameCodec.ReadClockName(
                    (ptr, cap, len) => NativeMethods.acacia_sprite_animator_get_clock(Entity, ptr, cap, len),
                    ThrowIfFailed
                )
            );
        set =>
            ClockNameCodec.WriteClockName(
                value.ToString(),
                allowEmpty: false,
                (ptr, len) => NativeMethods.acacia_sprite_animator_set_clock(Entity, ptr, len),
                ThrowIfFailed
            );
    }

    /// <summary>
    /// <c>true</c> only on the frame a <c>Once</c> clip finished.
    /// </summary>
    public unsafe bool JustFinished
    {
        get
        {
            byte finished = 0;
            StatusCode status = NativeMethods.acacia_sprite_animator_just_finished(Entity, (IntPtr)(&finished));
            ThrowIfFailed(status);
            return ReadBoolByte(finished, nameof(JustFinished));
        }
    }

    /// <summary>
    /// Index of the currently-resolved frame, or <c>-1</c> when the bound clip
    /// has not finished loading.
    /// </summary>
    public unsafe int CurrentFrame
    {
        get
        {
            int frame = -1;
            StatusCode status = NativeMethods.acacia_sprite_animator_current_frame(Entity, (IntPtr)(&frame));
            ThrowIfFailed(status);
            if (frame < -1)
                throw new InvalidOperationException($"SpriteAnimator current frame returned invalid index {frame}.");
            return frame;
        }
    }

    private static bool ReadBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException($"{name} returned invalid boolean byte {value}.");
        return value != 0;
    }

    private static void ThrowIfFailed(StatusCode status) =>
        SpritePlayException.ThrowIfFailed(status, "Native SpriteAnimator call failed");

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
            NativeMethods.acacia_sprite_animator_play_owned(
                Entity,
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
            ThrowIfFailed(NativeMethods.acacia_sprite_animator_query_playback(Entity, Ffi(handle), (nint)(&result)));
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
        ThrowIfFailed(NativeMethods.acacia_sprite_animator_stop_playback(Entity, Ffi(handle)));
    }

    /// <summary>
    /// Give up a handle and reclaim its result, which then reads
    /// <see cref="PlaybackResult.Unknown"/>. A running playback keeps playing.
    /// </summary>
    public void ReleasePlayback(PlaybackHandle handle)
    {
        RequireHandle(handle, nameof(handle));
        ThrowIfFailed(NativeMethods.acacia_sprite_animator_release_playback(Entity, Ffi(handle)));
    }

    /// <summary>An owner has exited: stop what it still plays and reclaim its results.</summary>
    public void ReleaseOwner(PlaybackOwner owner)
    {
        if (owner == PlaybackOwner.None)
            throw new ArgumentException("Playback owner is empty.", nameof(owner));
        ThrowIfFailed(NativeMethods.acacia_sprite_animator_release_playback_owner(Entity, owner.Value));
    }

    private static FfiPlaybackHandle Ffi(PlaybackHandle handle) => new() { Id = handle._id };

    private static void RequireHandle(PlaybackHandle handle, string argumentName)
    {
        if (!handle.IsValid)
            throw new ArgumentException("Playback handle is invalid.", argumentName);
    }
}

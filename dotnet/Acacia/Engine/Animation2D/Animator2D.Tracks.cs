#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation2D;

public sealed partial class Animator2D
{
    /// <summary>
    /// Play <paramref name="clip"/> on <paramref name="track"/> and return a tracked playback handle.
    /// <paramref name="fade"/> is that of <see cref="TrackPlayOptions.Fade"/>.
    /// </summary>
    public unsafe AnimationPlayback2D PlayTrack(
        int track,
        AssetRef<AnimationClip2DAsset> clip,
        bool looped = false,
        TrackMixBlend mixBlend = TrackMixBlend.Replace,
        float speed = 1f,
        AnimationFade? fade = null,
        PlaybackOwner owner = default
    )
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        if (clip.IsEmpty)
            throw new ArgumentException("Clip reference must not be empty.", nameof(clip));
        EnumGuards.ThrowIfUndefined(mixBlend, nameof(mixBlend));
        AnimationGuards.RequireFinite(speed, nameof(speed));
        AnimationGuards.RequireNonNegative(speed, nameof(speed));
        if (fade is { } given)
            RequireFade(given, nameof(fade));

        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(clip.Id.Value, new Span<byte>(idBytes, 16));
        FfiPlaybackHandle result;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_play_track(
                Entity,
                (uint)track,
                (IntPtr)idBytes,
                looped ? (byte)1 : (byte)0,
                (byte)mixBlend,
                speed,
                fade.HasValue ? (byte)1 : (byte)0,
                fade.GetValueOrDefault().Seconds,
                fade.GetValueOrDefault().Curve.Wire,
                owner.Value,
                (nint)(&result)
            ),
            "Animator2D track play failed"
        );
        return NewPlayback(result);
    }

    /// <summary>
    /// Play <paramref name="clip"/> on <paramref name="track"/> using full <see cref="TrackPlayOptions"/>.
    /// </summary>
    public unsafe AnimationPlayback2D PlayTrack(
        int track,
        AssetRef<AnimationClip2DAsset> clip,
        TrackPlayOptions options
    )
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        if (clip.IsEmpty)
            throw new ArgumentException("Clip reference must not be empty.", nameof(clip));
        RequireTrackPlayOptions(options, nameof(options));

        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(clip.Id.Value, new Span<byte>(idBytes, 16));
        FfiPlaybackHandle result;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_play_track_options(
                Entity,
                (uint)track,
                (IntPtr)idBytes,
                options.Looped ? (byte)1 : (byte)0,
                (byte)options.MixBlend,
                options.Alpha,
                options.Speed,
                options.Fade.HasValue ? (byte)1 : (byte)0,
                options.Fade.GetValueOrDefault().Seconds,
                options.Fade.GetValueOrDefault().Curve.Wire,
                options.HoldPrevious ? (byte)1 : (byte)0,
                options.ShortestRotation ? (byte)1 : (byte)0,
                options.EventThreshold,
                options.AttachmentThreshold,
                options.DrawOrderThreshold,
                options.Owner.Value,
                (nint)(&result)
            ),
            "Animator2D track play failed"
        );
        return NewPlayback(result);
    }

    /// <summary>
    /// Chain <paramref name="clip"/> onto the track holding <paramref name="predecessor"/>.
    /// </summary>
    public AnimationPlayback2D ThenTrack(
        PlaybackHandle predecessor,
        AssetRef<AnimationClip2DAsset> clip,
        float delay = 0f
    ) => ThenTrack(predecessor, clip, new TrackPlayOptions(), delay);

    /// <summary>
    /// Chain <paramref name="clip"/> onto the track holding <paramref name="predecessor"/>.
    /// </summary>
    public unsafe AnimationPlayback2D ThenTrack(
        PlaybackHandle predecessor,
        AssetRef<AnimationClip2DAsset> clip,
        TrackPlayOptions options,
        float delay = 0f
    )
    {
        RequireHandle(predecessor, nameof(predecessor));
        if (clip.IsEmpty)
            throw new ArgumentException("Clip reference must not be empty.", nameof(clip));
        RequireTrackPlayOptions(options, nameof(options));
        AnimationGuards.RequireFinite(delay, nameof(delay));
        AnimationGuards.RequireNonNegative(delay, nameof(delay));

        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(clip.Id.Value, new Span<byte>(idBytes, 16));
        FfiPlaybackHandle result;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_then_track(
                Entity,
                Ffi(predecessor),
                (IntPtr)idBytes,
                options.Looped ? (byte)1 : (byte)0,
                (byte)options.MixBlend,
                options.Alpha,
                options.Speed,
                options.Fade.HasValue ? (byte)1 : (byte)0,
                options.Fade.GetValueOrDefault().Seconds,
                options.Fade.GetValueOrDefault().Curve.Wire,
                options.HoldPrevious ? (byte)1 : (byte)0,
                options.ShortestRotation ? (byte)1 : (byte)0,
                options.EventThreshold,
                options.AttachmentThreshold,
                options.DrawOrderThreshold,
                options.Owner.Value,
                delay,
                (nint)(&result)
            ),
            "Animator2D track follow-on failed"
        );
        return NewPlayback(result);
    }

    /// <summary>
    /// Chain an empty fade-out onto the track holding <paramref name="predecessor"/>.
    /// </summary>
    public unsafe AnimationPlayback2D ThenEmptyTrack(
        PlaybackHandle predecessor,
        AnimationFade fade = default,
        float delay = 0f
    )
    {
        RequireHandle(predecessor, nameof(predecessor));
        RequireFade(fade, nameof(fade));
        AnimationGuards.RequireFinite(delay, nameof(delay));
        AnimationGuards.RequireNonNegative(delay, nameof(delay));

        FfiPlaybackHandle result;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_then_empty_track(
                Entity,
                Ffi(predecessor),
                fade.Seconds,
                fade.Curve.Wire,
                delay,
                (nint)(&result)
            ),
            "Animator2D empty track follow-on failed"
        );
        return NewPlayback(result);
    }

    /// <summary>Register a directed <c>(from, to)</c> clip crossfade on this animator.</summary>
    public unsafe void SetMix(
        AssetRef<AnimationClip2DAsset> from,
        AssetRef<AnimationClip2DAsset> to,
        AnimationFade fade
    )
    {
        if (from.IsEmpty)
            throw new ArgumentException("Source clip reference must not be empty.", nameof(from));
        if (to.IsEmpty)
            throw new ArgumentException("Target clip reference must not be empty.", nameof(to));
        RequireFade(fade, nameof(fade));

        byte* fromBytes = stackalloc byte[16];
        byte* toBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(from.Id.Value, new Span<byte>(fromBytes, 16));
        UuidConvert.ToBigEndian(to.Id.Value, new Span<byte>(toBytes, 16));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_mix(
                Entity,
                (IntPtr)fromBytes,
                (IntPtr)toBytes,
                fade.Seconds,
                fade.Curve.Wire
            ),
            "Animator2D set mix failed"
        );
    }

    /// <summary>Crossfade <paramref name="track"/> out to the setup pose over <paramref name="fade"/>.</summary>
    public void SetEmptyTrack(int track, AnimationFade fade = default)
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        RequireFade(fade, nameof(fade));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_empty_track(Entity, (uint)track, fade.Seconds, fade.Curve.Wire),
            "Animator2D set empty track failed"
        );
    }

    /// <summary>Immediately clear <paramref name="track"/>.</summary>
    public void ClearTrack(int track)
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_track(Entity, (uint)track),
            "Animator2D clear track failed"
        );
    }

    /// <summary>Immediately clear all tracks.</summary>
    public void ClearTracks() =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_tracks(Entity),
            "Animator2D clear tracks failed"
        );

    /// <summary>Return the active playback on <paramref name="track"/>, or default when empty.</summary>
    public unsafe AnimationPlayback2D GetTrackPlayback(int track)
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        FfiPlaybackHandle result;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_get_track_playback(Entity, (uint)track, (nint)(&result)),
            "Animator2D track playback read failed"
        );
        var handle = new PlaybackHandle(result.Id);
        return handle.IsValid ? new AnimationPlayback2D(this, handle) : default;
    }

    /// <summary>Read the blend alpha of the active entry on <paramref name="track"/>.</summary>
    public unsafe bool TryGetTrackAlpha(int track, out float alpha)
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        byte has = 0;
        float value = 0f;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_get_track_alpha(Entity, (uint)track, (IntPtr)(&has), (IntPtr)(&value)),
            "Animator2D track alpha read failed"
        );
        if (Animation2DInterop.ReadBoolByte(has, nameof(TryGetTrackAlpha)))
        {
            alpha = value;
            return true;
        }
        alpha = 0f;
        return false;
    }

    /// <summary>Set the blend alpha in <c>[0, 1]</c> of the active entry on <paramref name="track"/>.</summary>
    public void SetTrackAlpha(int track, float alpha)
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        RequireUnitWeight(alpha, nameof(alpha));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_track_alpha(Entity, (uint)track, alpha),
            "Animator2D track alpha write failed"
        );
    }

    /// <summary>Read the speed multiplier of the active entry on <paramref name="track"/>.</summary>
    public unsafe bool TryGetTrackSpeed(int track, out float speed)
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        byte has = 0;
        float value = 0f;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_get_track_speed(Entity, (uint)track, (IntPtr)(&has), (IntPtr)(&value)),
            "Animator2D track speed read failed"
        );
        if (Animation2DInterop.ReadBoolByte(has, nameof(TryGetTrackSpeed)))
        {
            speed = value;
            return true;
        }
        speed = 0f;
        return false;
    }

    /// <summary>Set the finite non-negative speed multiplier of the active entry on <paramref name="track"/>.</summary>
    public void SetTrackSpeed(int track, float speed)
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        AnimationGuards.RequireFinite(speed, nameof(speed));
        AnimationGuards.RequireNonNegative(speed, nameof(speed));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_track_speed(Entity, (uint)track, speed),
            "Animator2D track speed write failed"
        );
    }

    /// <summary>Read the raw cursor in seconds of the active entry on <paramref name="track"/>.</summary>
    public unsafe bool TryGetTrackTime(int track, out float seconds)
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        byte has = 0;
        float value = 0f;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_get_track_time(Entity, (uint)track, (IntPtr)(&has), (IntPtr)(&value)),
            "Animator2D track time read failed"
        );
        if (Animation2DInterop.ReadBoolByte(has, nameof(TryGetTrackTime)))
        {
            seconds = value;
            return true;
        }
        seconds = 0f;
        return false;
    }

    /// <summary>Seek the active entry on <paramref name="track"/> to <paramref name="seconds"/>.</summary>
    public void SeekTrack(int track, float seconds)
    {
        if (track < 0)
            throw new ArgumentOutOfRangeException(nameof(track), track, "Track index must not be negative.");
        AnimationGuards.RequireFinite(seconds, nameof(seconds));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_seek_track(Entity, (uint)track, seconds),
            "Animator2D seek track failed"
        );
    }

    /// <summary>Read a playback's result and remaining contribution.</summary>
    public PlaybackStatus QueryPlayback(PlaybackHandle handle)
    {
        if (!handle.IsValid)
            return PlaybackStatus.Unknown;
        unsafe
        {
            FfiPlaybackStatus result;
            Animator2DException.ThrowIfFailed(
                NativeMethods.acacia_animator2d_query_playback(Entity, Ffi(handle), (nint)(&result)),
                "Animator2D playback query failed"
            );
            var playbackResult = (PlaybackResult)result.Result;
            var contribution = (PlaybackContribution)result.Contribution;
            EnumGuards.ThrowIfUndefined(playbackResult, nameof(PlaybackStatus.Result));
            EnumGuards.ThrowIfUndefined(contribution, nameof(PlaybackStatus.Contribution));
            return new PlaybackStatus(playbackResult, contribution);
        }
    }

    /// <summary>Stop an owned playback.</summary>
    public void StopPlayback(PlaybackHandle handle, PlaybackStop stop = PlaybackStop.BlendOut)
    {
        RequireHandle(handle, nameof(handle));
        EnumGuards.ThrowIfUndefined(stop, nameof(stop));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_stop_playback(Entity, Ffi(handle), (byte)stop),
            "Animator2D playback stop failed"
        );
    }

    /// <summary>Release a playback handle and reclaim its stored outcome.</summary>
    public void ReleasePlayback(PlaybackHandle handle)
    {
        RequireHandle(handle, nameof(handle));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_release_playback(Entity, Ffi(handle)),
            "Animator2D playback release failed"
        );
    }

    /// <summary>Stop and release all playbacks owned by <paramref name="owner"/>.</summary>
    public void ReleaseOwner(PlaybackOwner owner, PlaybackStop stop = PlaybackStop.BlendOut)
    {
        if (owner == PlaybackOwner.None)
            throw new ArgumentException("Playback owner is empty.", nameof(owner));
        EnumGuards.ThrowIfUndefined(stop, nameof(stop));
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_release_playback_owner(Entity, owner.Value, (byte)stop),
            "Animator2D owner release failed"
        );
    }

    private AnimationPlayback2D NewPlayback(FfiPlaybackHandle result)
    {
        var playback = new PlaybackHandle(result.Id);
        if (!playback.IsValid)
            throw new InvalidOperationException("Animator2D track play returned an invalid handle.");
        return new AnimationPlayback2D(this, playback);
    }

    private static FfiPlaybackHandle Ffi(PlaybackHandle handle) => new() { Id = handle._id };

    private static void RequireHandle(PlaybackHandle handle, string argumentName)
    {
        if (!handle.IsValid)
            throw new ArgumentException("Playback handle is invalid.", argumentName);
    }

    private static void RequireTrackPlayOptions(TrackPlayOptions options, string argumentName)
    {
        EnumGuards.ThrowIfUndefined(options.MixBlend, $"{argumentName}.{nameof(TrackPlayOptions.MixBlend)}");
        if (options.Fade is { } fade)
            RequireFade(fade, $"{argumentName}.{nameof(TrackPlayOptions.Fade)}");
        RequireUnitWeight(options.Alpha, $"{argumentName}.{nameof(TrackPlayOptions.Alpha)}");
        AnimationGuards.RequireFinite(options.Speed, $"{argumentName}.{nameof(TrackPlayOptions.Speed)}");
        AnimationGuards.RequireNonNegative(options.Speed, $"{argumentName}.{nameof(TrackPlayOptions.Speed)}");
        RequireUnitWeight(options.EventThreshold, $"{argumentName}.{nameof(TrackPlayOptions.EventThreshold)}");
        RequireUnitWeight(
            options.AttachmentThreshold,
            $"{argumentName}.{nameof(TrackPlayOptions.AttachmentThreshold)}"
        );
        RequireUnitWeight(options.DrawOrderThreshold, $"{argumentName}.{nameof(TrackPlayOptions.DrawOrderThreshold)}");
    }
}

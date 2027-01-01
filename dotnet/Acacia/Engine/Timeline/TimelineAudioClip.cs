using Acacia.Engine.Audio;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Audio-track clip carrying an <see cref="AssetRef{AudioClipAsset}"/> reference plus an
/// optional fade-out duration applied when the clip exits.
/// </summary>
/// <remarks>
/// Volume/playback rate curves can be layered through additional
/// <see cref="TimelineCurveClip{T}"/> tracks bound to <c>AudioSource2D</c> or
/// <c>AudioSource3D</c> volume and playback rate properties; keeping the audio clip itself minimal keeps the binder
/// dispatch fast for the common case (fire-and-forget cue at clip start).
/// </remarks>
public sealed class TimelineAudioClip : TimelineClip
{
    /// <summary>The audio clip asset to play when this clip enters.</summary>
    public AssetRef<AudioClipAsset> Sound { get; }

    /// <summary>
    /// Optional fade duration in seconds applied to this clip's own voice when it stops at clip exit, on a player stop,
    /// or on a track mute.
    /// </summary>
    public float FadeOutSeconds { get; internal set; }

    /// <summary>Construct an audio clip with timing and a sound reference.</summary>
    internal TimelineAudioClip(TimelineClipId id, float startTime, float duration, AssetRef<AudioClipAsset> sound)
        : base(id, startTime, duration)
    {
        Sound = sound;
    }
}

namespace Acacia.Engine.Audio;

/// <summary>How one voice plays. Unset, it plays the whole clip once on the master bus at full volume.</summary>
public readonly record struct AudioPlayOptions
{
    private readonly float? _volume;
    private readonly float? _playbackRate;
    private readonly IReadOnlyList<float>? _markerPositions;
    private readonly bool _ignoresClipMarkers;

    /// <summary>Plays the clip as a soundfield, which decodes its own channels.</summary>
    public AudioAmbisonicOptions? Ambisonic { get; init; }

    /// <summary>Gains from each clip channel to each bus channel; null maps them by layout.</summary>
    public AudioChannelMixMatrix? MixMatrix { get; init; }
    public AudioConcurrencyOptions Concurrency { get; init; }

    /// <summary>Tempo and pitch, each on its own.</summary>
    public AudioTimeStretchOptions TimeStretch { get; init; }
    internal AudioPreset? Preset { get; init; }

    /// <summary>The spatializer of a placed voice; null takes the one of the mixer settings.</summary>
    public AudioSpatializer? Spatializer { get; init; }
    public AudioListenerSelection Listeners { get; init; }

    /// <summary>The bus the voice plays on. Defaults to the master bus.</summary>
    public AudioBusId Bus { get; init; }

    /// <summary>Linear volume. Defaults to 1.</summary>
    public float Volume
    {
        get => _volume ?? 1f;
        init => _volume = AudioUnset.Store(value, 1f);
    }

    /// <summary>
    /// Source speed and pitch together, clamped to 1/16..4. Defaults to 1. Use TimeStretch for independent control.
    /// </summary>
    public float PlaybackRate
    {
        get => _playbackRate ?? 1f;
        init => _playbackRate = AudioUnset.Store(value, 1f);
    }

    /// <summary>Stereo pan, from -1.0 left to 1.0 right.</summary>
    public float Pan { get; init; }

    /// <summary>Start position in seconds.</summary>
    public float StartTime { get; init; }
    public bool Looping { get; init; }

    /// <summary>Source frame loop bounds, with an exclusive end. Supplying a region enables looping.</summary>
    public AudioLoopRegion? LoopRegion { get; init; }

    /// <summary>
    /// Marker positions in source seconds. A nonempty list replaces imported clip cues; marker indices refer to this
    /// list.
    /// </summary>
    public IReadOnlyList<float> MarkerPositions
    {
        get => _markerPositions ?? [];
        init => _markerPositions = value;
    }

    /// <summary>
    /// Use imported clip cues when MarkerPositions is empty. Defaults to true; marker indices refer to
    /// AudioClipAsset.Cues.
    /// </summary>
    public bool UseClipMarkers
    {
        get => !_ignoresClipMarkers;
        init => _ignoresClipMarkers = !value;
    }

    /// <summary>Higher values are kept first when voices run out. Defaults to 128.</summary>
    public AudioPriority Priority { get; init; }

    /// <summary>Fade-in applied when the voice starts.</summary>
    public AudioFade FadeIn { get; init; }

    /// <summary>How a placed voice falls off with distance; null takes the default fall-off.</summary>
    public AudioAttenuation? Attenuation { get; init; }
    public AudioCone? Cone { get; init; }
    public AudioOcclusion Occlusion { get; init; }
    public AudioPlacement? Placement { get; init; }
    public AudioScheduledTime? StartAt { get; init; }

    /// <summary>
    /// Retain the next grid position, following tempo edits until playback starts. Immediate plays immediately.
    /// </summary>
    public Quantization? Quantize { get; init; }
}

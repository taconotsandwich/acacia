namespace Acacia.Engine.Audio;

/// <summary>Per-play overrides for one audio playback request.</summary>
public readonly record struct AudioPlayOptions
{
    public AudioChannelMixMatrix? MixMatrix { get; init; }
    public AudioAmbisonicOptions? Ambisonic { get; init; }
    public AudioListenerSelection? Listeners { get; init; }
    public AudioConcurrencyOptions? Concurrency { get; init; }
    public AudioTimeStretchOptions? TimeStretch { get; init; }
    internal AudioPreset? Preset { get; init; }
    public AudioSpatializer? Spatializer { get; init; }

    /// <summary>Bus route override.</summary>
    public AudioBusId? Bus { get; init; }

    /// <summary>Linear volume override.</summary>
    public float? Volume { get; init; }

    /// <summary>
    /// Coupled source speed and pitch multiplier, clamped to 1/16..4. Use TimeStretch for independent control.
    /// </summary>
    public float? PlaybackRate { get; init; }

    /// <summary>Stereo pan override, from -1.0 left to 1.0 right.</summary>
    public float? Pan { get; init; }

    /// <summary>Start position in seconds.</summary>
    public float? StartTime { get; init; }

    /// <summary>Looping override.</summary>
    public bool? Looping { get; init; }

    /// <summary>Source frame loop bounds, with an exclusive end. Supplying a region enables looping.</summary>
    public AudioLoopRegion? LoopRegion { get; init; }

    /// <summary>
    /// Marker positions in source seconds. A nonempty list replaces imported clip cues; marker indices refer to this
    /// list.
    /// </summary>
    public IReadOnlyList<float>? MarkerPositions { get; init; }

    /// <summary>
    /// Use imported clip cues when MarkerPositions is empty. Defaults to true; marker indices refer to
    /// AudioClipAsset.Cues.
    /// </summary>
    public bool? UseClipMarkers { get; init; }

    /// <summary>Voice priority. Higher values are retained first under voice pressure.</summary>
    public AudioPriority? Priority { get; init; }

    /// <summary>Fade-in applied when the voice starts.</summary>
    public AudioFade? FadeIn { get; init; }

    /// <summary>Spatial attenuation override.</summary>
    public AudioAttenuation? Attenuation { get; init; }
    public AudioCone? Cone { get; init; }
    public AudioOcclusion? Occlusion { get; init; }
    public AudioPlacement? Placement { get; init; }
    public AudioScheduledTime? StartAt { get; init; }

    /// <summary>
    /// Retain the next grid position, following tempo edits until playback starts. Immediate plays immediately.
    /// </summary>
    public Quantization? Quantize { get; init; }
}

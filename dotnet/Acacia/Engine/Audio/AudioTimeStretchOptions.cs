namespace Acacia.Engine.Audio;

/// <summary>Independent clip/PCM tempo and musical pitch. Quality is fixed when processing is first enabled.</summary>
public readonly record struct AudioTimeStretchOptions(
    float Tempo,
    float TransposeSemitones,
    AudioTimeStretchQuality Quality
)
{
    public AudioTimeStretchOptions()
        : this(1, 0, AudioTimeStretchQuality.Balanced) { }

    internal void Validate()
    {
        if (!float.IsFinite(Tempo) || Tempo < 0.25f || Tempo > 4)
            throw new ArgumentOutOfRangeException(nameof(Tempo));
        if (!float.IsFinite(TransposeSemitones) || TransposeSemitones < -24 || TransposeSemitones > 24)
            throw new ArgumentOutOfRangeException(nameof(TransposeSemitones));
        if (Quality > AudioTimeStretchQuality.HighQuality)
            throw new ArgumentOutOfRangeException(nameof(Quality));
    }
}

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
        AudioGuards.RequireParameter(Tempo is >= 0.25f and <= 4f, "tempo", "must be finite and in 0.25..=4.0");
        AudioGuards.RequireParameter(
            TransposeSemitones is >= -24f and <= 24f,
            "transposition",
            "must be finite and in -24..=24 semitones"
        );
        if (Quality > AudioTimeStretchQuality.HighQuality)
            throw new ArgumentOutOfRangeException(nameof(Quality));
    }
}

namespace Acacia.Engine.Audio;

/// <summary>
/// Independent clip/PCM tempo and musical pitch. Quality is fixed when processing is first enabled. Unset, it plays as
/// recorded: tempo 1, no transposition, <see cref="AudioTimeStretchQuality.Balanced"/>.
/// </summary>
public readonly record struct AudioTimeStretchOptions
{
    private readonly float? _tempo;

    public AudioTimeStretchOptions(
        float tempo = 1f,
        float transposeSemitones = 0f,
        AudioTimeStretchQuality quality = AudioTimeStretchQuality.Balanced
    )
    {
        Tempo = tempo;
        TransposeSemitones = transposeSemitones;
        Quality = quality;
    }

    /// <summary>Speed without a change of pitch, from 0.25 to 4. Defaults to 1.</summary>
    public float Tempo
    {
        get => _tempo ?? 1f;
        init => _tempo = AudioUnset.Store(value, 1f);
    }

    /// <summary>Change of pitch without a change of speed, from -24 to 24 semitones.</summary>
    public float TransposeSemitones { get; init; }

    public AudioTimeStretchQuality Quality { get; init; }

    internal void Validate()
    {
        AudioGuards.RequireParameter(Tempo is >= 0.25f and <= 4f, "tempo", "must be finite and in 0.25..=4.0");
        AudioGuards.RequireParameter(
            TransposeSemitones is >= -24f and <= 24f,
            "transposition",
            "must be finite and in -24..=24 semitones"
        );
        EnumGuards.ThrowIfUndefined(Quality, nameof(Quality));
    }
}

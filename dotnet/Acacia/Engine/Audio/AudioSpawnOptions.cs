namespace Acacia.Engine.Audio;

/// <summary>
/// Options for creating an audio source through <see cref="Audio.Spawn3D"/> or <see cref="Audio.Spawn2D"/>.
/// </summary>
public readonly record struct AudioSpawnOptions
{
    private readonly bool _waits;

    /// <summary>Where to spawn or attach the audio source.</summary>
    public AudioPlacement? Placement { get; init; }

    /// <summary>Whether the source plays at once. Defaults to true.</summary>
    public bool AutoPlay
    {
        get => !_waits;
        init => _waits = !value;
    }

    /// <summary>
    /// Whether a runtime node owned by the spawned audio component should be destroyed after non-looping playback.
    /// </summary>
    public bool AutoDestroy { get; init; }

    /// <summary>How the first voice plays when <see cref="AutoPlay"/> is true.</summary>
    public AudioPlayOptions Playback { get; init; }
}

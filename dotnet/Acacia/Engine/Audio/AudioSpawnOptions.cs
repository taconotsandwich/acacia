namespace Acacia.Engine.Audio;

/// <summary>
/// Options for creating an audio source through <see cref="Audio.Spawn3D"/> or <see cref="Audio.Spawn2D"/>.
/// </summary>
public readonly record struct AudioSpawnOptions
{
    /// <summary>Where to spawn or attach the audio source.</summary>
    public AudioPlacement? Placement { get; init; }

    /// <summary>Whether the spawned component should begin playback immediately. Defaults to true.</summary>
    public bool? AutoPlay { get; init; }

    /// <summary>
    /// Whether a runtime node owned by the spawned audio component should be destroyed after non-looping playback.
    /// </summary>
    public bool AutoDestroy { get; init; }

    /// <summary>Playback options used when <see cref="AutoPlay"/> is true.</summary>
    public AudioPlayOptions Playback { get; init; }

    internal bool ShouldAutoPlay => AutoPlay ?? true;
}

namespace Acacia.Engine.Audio;

/// <summary>
/// What places a voice between the speakers, by its registered name: one of the engine's own, or one an audio plugin
/// registers. Unset, it is <see cref="Panning"/>.
/// </summary>
public readonly record struct AudioSpatializer
{
    private const string PanningName = "panning";

    private readonly string? _name;

    /// <summary>The spatializer registered as <paramref name="name"/>.</summary>
    public AudioSpatializer(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        _name = name == PanningName ? null : name;
    }

    /// <summary>Equal-power panning between the speakers.</summary>
    public static AudioSpatializer Panning => default;

    /// <summary>Binaural rendering for headphones with measured head responses.</summary>
    public static AudioSpatializer Hrtf => new("hrtf");

    /// <summary>The name it is registered under.</summary>
    public string Name => _name ?? PanningName;

    public override string ToString() => Name;
}

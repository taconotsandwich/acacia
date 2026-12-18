namespace Acacia.Engine.Audio;

/// <summary>Stable generated identifier for an audio mixer bus.</summary>
public readonly record struct AudioBusId(uint Value)
{
    /// <summary>Root master output bus.</summary>
    public static AudioBusId Master => new(0);

    /// <summary>Default music bus.</summary>
    public static AudioBusId Music => new(1);

    /// <summary>Default sound-effects bus.</summary>
    public static AudioBusId Sfx => new(2);

    /// <summary>Default voice/dialogue bus.</summary>
    public static AudioBusId Voice => new(3);

    /// <summary>Default user-interface bus.</summary>
    public static AudioBusId UI => new(4);
}

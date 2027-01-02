namespace Acacia.Engine.Audio;

/// <summary>
/// A bus of the project's mixer. <see cref="AudioMixer.GetBus(string)"/> finds one by its name, and the generated bus
/// class holds those of the project.
/// </summary>
public readonly record struct AudioBusId
{
    internal AudioBusId(uint value) => Value = value;

    public uint Value { get; }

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

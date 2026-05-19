namespace Acacia.Engine;

/// <summary>Typed access to audio mixer buses.</summary>
public static class AudioMixer
{
    /// <summary>The root master bus.</summary>
    public static AudioBus MasterBus => GetBus(AudioBusId.Master);

    /// <summary>The default music bus.</summary>
    public static AudioBus MusicBus => GetBus(AudioBusId.Music);

    /// <summary>The default sound-effects bus.</summary>
    public static AudioBus SfxBus => GetBus(AudioBusId.Sfx);

    /// <summary>The default voice/dialogue bus.</summary>
    public static AudioBus VoiceBus => GetBus(AudioBusId.Voice);

    /// <summary>The default user-interface bus.</summary>
    public static AudioBus UiBus => GetBus(AudioBusId.Ui);

    /// <summary>Return a typed handle for a generated bus identifier.</summary>
    public static AudioBus GetBus(AudioBusId id) => new(id);
}

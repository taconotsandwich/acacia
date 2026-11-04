namespace Acacia.Engine;

/// <summary>How rooms turn into early reflections, one mirrored source per wall bounce.</summary>
public sealed record AudioReflectSettings
{
    /// <summary>Whether voices reflect off the walls of the room they share with a listener.</summary>
    public bool Enabled { get; init; }
    /// <summary>Bounces followed from the source, from one to four.</summary>
    public byte MaxOrder { get; init; } = 1;
    /// <summary>The most reflections one voice renders. The shortest paths stay.</summary>
    public ushort MaxReflections { get; init; } = 16;
    /// <summary>The longest path a reflection can travel, in meters.</summary>
    public float MaxDistance { get; init; } = 100f;
    /// <summary>Level of every reflection in decibels.</summary>
    public float LevelDb { get; init; }
}

public static partial class Audio
{
    /// <summary>Set how rooms turn into early reflections. Takes effect on the next room update.</summary>
    public static void SetReflectionSettings(AudioReflectSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);
        AudioInterop.Check(
            NativeMethods.acacia_audio_reflect_set_settings(
                settings.Enabled ? (byte)1 : (byte)0,
                settings.MaxOrder,
                settings.MaxReflections,
                settings.MaxDistance,
                settings.LevelDb),
            "Reflection settings change failed");
    }
}

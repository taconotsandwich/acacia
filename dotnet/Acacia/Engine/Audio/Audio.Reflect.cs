namespace Acacia.Engine.Audio;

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
                settings.LevelDb
            ),
            "Reflection settings change failed"
        );
    }
}

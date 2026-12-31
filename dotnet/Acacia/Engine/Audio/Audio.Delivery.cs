namespace Acacia.Engine.Audio;

public static partial class Audio
{
    /// <summary>Selects the language language documents resolve to. Running voices keep
    /// what they play and new starts use the new language. Throws, keeping the old
    /// language, unless every resident document's asset in it is already in a bank.</summary>
    public static unsafe void SetLanguage(string language)
    {
        byte[] utf8 = AudioBanks.Name(language);
        fixed (byte* text = utf8)
            AudioInterop.Check(
                NativeMethods.acacia_audio_delivery_set_language((IntPtr)text, utf8.Length),
                "Audio language change failed"
            );
    }

    /// <summary>The selected language, or null when none was ever selected.</summary>
    public static string? Language
    {
        get
        {
            string language = AudioInterop.ReadText(0, (_, buffer, capacity) =>
                NativeMethods.acacia_audio_delivery_get_language(buffer, capacity)
            );
            return language.Length == 0 ? null : language;
        }
    }
}

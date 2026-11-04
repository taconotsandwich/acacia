namespace Acacia.Engine;

/// <summary>A document naming one asset per language. Insert it into a bank to make
/// <see cref="Audio.SetLanguage"/> resolve its reference.</summary>
[AssetCatalogType("acacia.audio.audiolanguagevariants")]
public sealed class AudioLanguageVariantsAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal AudioLanguageVariantsAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}

public static partial class Audio
{
    /// <summary>Selects the language language documents resolve to. Running voices keep
    /// what they play and new starts use the new language. Throws, keeping the old
    /// language, unless every resident document's asset in it is already in a bank.</summary>
    public static unsafe void SetLanguage(string language)
    {
        byte[] utf8 = AudioBanks.Name(language);
        fixed (byte* text = utf8)
            AudioInterop.Check(NativeMethods.acacia_audio_delivery_set_language((IntPtr)text, utf8.Length), "Audio language change failed");
    }
}

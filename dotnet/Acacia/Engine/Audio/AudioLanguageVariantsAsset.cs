namespace Acacia.Engine.Audio;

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

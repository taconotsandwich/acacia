namespace Acacia.Engine.Rendering;

/// <summary>
/// A build-time baked shader asset. A compute shader is created from one that has a compute entry
/// point.
/// </summary>
[AssetCatalogType("acacia.shader.shader")]
public sealed class ShaderAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal ShaderAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}

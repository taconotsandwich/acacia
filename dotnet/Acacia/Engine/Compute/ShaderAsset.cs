namespace Acacia.Engine.Compute;

/// <summary>
/// A build-time baked compute shader asset. Create a <see cref="ComputeShader"/> from it to set
/// parameters and dispatch kernels.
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

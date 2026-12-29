#nullable enable

namespace Acacia.Engine.Lighting3D;

[AssetCatalogType("acacia.light3d.probevolumedata")]
internal sealed class ProbeVolumeDataAsset : Asset
{
    internal ProbeVolumeDataAsset(AssetId id, ulong handle)
    {
        Id = id;
        _ = handle;
    }
}

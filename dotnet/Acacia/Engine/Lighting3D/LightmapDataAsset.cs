#nullable enable

namespace Acacia.Engine.Lighting3D;

[AssetCatalogType("acacia.light3d.lightmapdata")]
internal sealed class LightmapDataAsset : Asset
{
    internal LightmapDataAsset(AssetId id, ulong handle)
    {
        Id = id;
        _ = handle;
    }
}

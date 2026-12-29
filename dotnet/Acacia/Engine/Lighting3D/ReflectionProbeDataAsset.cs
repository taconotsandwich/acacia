#nullable enable

namespace Acacia.Engine.Lighting3D;

[AssetCatalogType("acacia.light3d.reflectionprobedata")]
internal sealed class ReflectionProbeDataAsset : Asset
{
    internal ReflectionProbeDataAsset(AssetId id, ulong handle)
    {
        Id = id;
        _ = handle;
    }
}

#nullable enable
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Rendering;

public readonly partial struct BlitDesc
{
    /// <summary>The material that shades the blit, or <c>null</c> for a plain copy.</summary>
    public AssetRef<MaterialAsset>? Material
    {
        get => MaterialAssetId is { } id ? new AssetRef<MaterialAsset>(id) : null;
        init => MaterialAssetId = value?.Id;
    }
}

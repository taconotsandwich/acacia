#nullable enable
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Rendering;

public sealed partial class RendererListDesc
{
    /// <summary>The material every renderer draws with, or <c>null</c> for each renderer's own.</summary>
    public AssetRef<MaterialAsset>? OverrideMaterial
    {
        get => OverrideMaterialAssetId is { } id ? new AssetRef<MaterialAsset>(id) : null;
        init => OverrideMaterialAssetId = value?.Id;
    }
}

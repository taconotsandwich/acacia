#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaDecalFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Decal;
    public override string DisplayName => "Decals";
}

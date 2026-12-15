#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaWorldSpritesFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.WorldSprites;
    public override string DisplayName => "World Sprites";
}

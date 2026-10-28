#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaWorldSpritesFeature : AcaciaRendererFeatureAsset3D
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.WorldSprites;
    public override string DisplayName => "World Sprites";
}

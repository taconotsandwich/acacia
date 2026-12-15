#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaDeferredLightingFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DeferredLighting;
    public override string DisplayName => "Deferred Lighting";
}

#nullable enable
namespace Acacia.Engine.Rendering;

public sealed class AcaciaCompositeFeatureAsset : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Composite;
    public override string DisplayName => "Composite";
}

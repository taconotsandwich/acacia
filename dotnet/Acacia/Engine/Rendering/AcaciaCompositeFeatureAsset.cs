#nullable enable
namespace Acacia.Engine.Rendering;

public sealed class AcaciaCompositeFeatureAsset : AcaciaRenderFeatureAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Composite;
    public override string DisplayName => "Composite";
}

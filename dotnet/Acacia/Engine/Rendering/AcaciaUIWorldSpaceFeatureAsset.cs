#nullable enable

namespace Acacia.Engine.Rendering;

public sealed class AcaciaUIWorldSpaceFeatureAsset : AcaciaRenderFeatureAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UIWorldSpace;
    public override string DisplayName => "UI World Space";
}

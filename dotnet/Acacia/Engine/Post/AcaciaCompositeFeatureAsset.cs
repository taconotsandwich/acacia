#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Post;

public sealed class AcaciaCompositeFeatureAsset : AcaciaRenderFeatureAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Composite;
    public override string DisplayName => "Composite";
}

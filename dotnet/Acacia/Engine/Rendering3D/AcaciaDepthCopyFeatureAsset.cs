#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaDepthCopyFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DepthCopy;
    public override string DisplayName => "Depth Copy";
}

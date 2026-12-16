#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaGBufferFeatureAsset : AcaciaRenderFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.GBuffer;
    public override string DisplayName => "GBuffer";
}

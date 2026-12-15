#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaOpaqueFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.OpaqueUnlit;
    public override string DisplayName => "Opaque";
}

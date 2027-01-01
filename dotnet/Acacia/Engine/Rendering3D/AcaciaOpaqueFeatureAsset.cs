#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.opaquefeature")]
public sealed class AcaciaOpaqueFeatureAsset : AcaciaRenderFeature3DAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Opaque;
    public override string DisplayName => "Opaque";
}

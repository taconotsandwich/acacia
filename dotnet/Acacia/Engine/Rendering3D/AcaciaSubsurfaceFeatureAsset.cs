#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.subsurfacefeature")]
public sealed class AcaciaSubsurfaceFeatureAsset : AcaciaRenderFeature3DAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Subsurface;
    public override string DisplayName => "Subsurface Scattering";
}

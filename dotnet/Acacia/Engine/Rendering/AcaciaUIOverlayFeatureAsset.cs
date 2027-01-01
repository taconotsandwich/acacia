#nullable enable

namespace Acacia.Engine.Rendering;

[NoRustTwin("Authoring UI render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.uipaint.uioverlayfeature")]
public sealed class AcaciaUIOverlayFeatureAsset : AcaciaRenderFeatureAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UIOverlay;
    public override string DisplayName => "UI Overlay";
}

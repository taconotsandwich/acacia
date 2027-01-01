#nullable enable

namespace Acacia.Engine.Rendering;

[NoRustTwin("Authoring UI render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.uipaint.uiworldspacefeature")]
public sealed class AcaciaUIWorldSpaceFeatureAsset : AcaciaRenderFeatureAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UIWorldSpace;
    public override string DisplayName => "UI World Space";
}

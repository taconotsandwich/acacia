#nullable enable

namespace Acacia.Engine.Rendering;

[NoRustTwin("Authoring UI render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.uipaint.uiscreencamerafeature")]
public sealed class AcaciaUIScreenCameraFeatureAsset : AcaciaRenderFeatureAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UIScreenCamera;
    public override string DisplayName => "UI Screen Camera";
}

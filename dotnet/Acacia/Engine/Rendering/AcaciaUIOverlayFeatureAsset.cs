#nullable enable

namespace Acacia.Engine.Rendering;

public sealed class AcaciaUIOverlayFeatureAsset : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UIOverlay;
    public override string DisplayName => "UI Overlay";
}

#nullable enable

namespace Acacia.Engine.Rendering;

public sealed class AcaciaUIOverlayFeatureAsset : AcaciaRenderFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UIOverlay;
    public override string DisplayName => "UI Overlay";
}

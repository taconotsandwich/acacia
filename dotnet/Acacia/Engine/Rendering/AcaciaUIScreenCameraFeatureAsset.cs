#nullable enable

namespace Acacia.Engine.Rendering;

public sealed class AcaciaUIScreenCameraFeatureAsset : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UIScreenCamera;
    public override string DisplayName => "UI Screen Camera";
}

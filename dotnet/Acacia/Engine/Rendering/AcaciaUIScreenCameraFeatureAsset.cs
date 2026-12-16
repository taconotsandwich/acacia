#nullable enable

namespace Acacia.Engine.Rendering;

public sealed class AcaciaUIScreenCameraFeatureAsset : AcaciaRenderFeatureAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UIScreenCamera;
    public override string DisplayName => "UI Screen Camera";
}

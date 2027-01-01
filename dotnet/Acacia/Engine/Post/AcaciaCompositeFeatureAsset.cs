#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Post;

[NoRustTwin("Authoring render feature asset; runtime adjustments use CameraRenderOverrides and Zone overrides.")]
[AssetCatalogType("acacia.post.compositefeature")]
public sealed class AcaciaCompositeFeatureAsset : AcaciaRenderFeatureAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Composite;
    public override string DisplayName => "Composite";
}

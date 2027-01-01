#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Post;

[NoRustTwin("Authoring render feature asset; runtime adjustments use CameraRenderOverrides and Zone overrides.")]
[AssetCatalogType("acacia.post.tonemapfeature")]
public sealed class AcaciaTonemapFeatureAsset : AcaciaRenderFeatureAsset
{
    [SerializeField]
    [Group("Tonemap")]
    [InspectorName("Contrast")]
    [InspectorOrder(10)]
    [EndGroup]
    private float _contrast = 1.0f;

    public float Contrast
    {
        get => _contrast;
        set => _contrast = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Tonemap;
    public override string DisplayName => "Tonemap";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[] { Setting(nameof(_contrast), Contrast) };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Contrast) || Contrast < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_contrast), "must be finite and non-negative.");
    }
}

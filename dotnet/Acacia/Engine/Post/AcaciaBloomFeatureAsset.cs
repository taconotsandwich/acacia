#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Post;

[NoRustTwin("Authoring render feature asset; runtime adjustments use CameraRenderOverrides and Zone overrides.")]
[AssetCatalogType("acacia.post.bloomfeature")]
public sealed class AcaciaBloomFeatureAsset : AcaciaRenderFeatureAsset
{
    [SerializeField]
    [Group("Bloom")]
    [InspectorName("Threshold")]
    [InspectorOrder(10)]
    private float _threshold = 1.0f;

    [SerializeField]
    [InspectorName("Intensity")]
    [InspectorOrder(11)]
    private float _intensity = 0.8f;

    [SerializeField]
    [InspectorName("Scatter")]
    [InspectorOrder(12)]
    [Range(0.0f, 1.0f)]
    private float _scatter = 0.7f;

    [SerializeField]
    [InspectorName("Max Iterations")]
    [InspectorOrder(13)]
    [EndGroup]
    private int _maxIterations = 6;

    public float Threshold
    {
        get => _threshold;
        set => _threshold = value;
    }
    public float Intensity
    {
        get => _intensity;
        set => _intensity = value;
    }
    public float Scatter
    {
        get => _scatter;
        set => _scatter = value;
    }
    public int MaxIterations
    {
        get => _maxIterations;
        set => _maxIterations = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Bloom;
    public override string DisplayName => "Bloom";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_threshold), Threshold),
            Setting(nameof(_intensity), Intensity),
            Setting(nameof(_scatter), Scatter),
            Setting(nameof(_maxIterations), MaxIterations),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Threshold) || Threshold < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_threshold), "must be finite and non-negative.");
        if (!IsFinite(Intensity) || Intensity < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_intensity), "must be finite and non-negative.");
        if (!IsFinite(Scatter) || Scatter < 0.0f || Scatter > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_scatter), "must be finite and between 0 and 1.");
        if (MaxIterations < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxIterations), "must be at least 1.");
    }
}

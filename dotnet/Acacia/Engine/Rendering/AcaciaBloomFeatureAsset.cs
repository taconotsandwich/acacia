#nullable enable
namespace Acacia.Engine.Rendering;

public sealed class AcaciaBloomFeatureAsset : AcaciaRenderFeatureAsset
{
    [SerializeField]
    [Group("Bloom")]
    [InspectorName("Threshold")]
    [InspectorOrder(10)]
    internal float threshold = 1.0f;

    [SerializeField]
    [InspectorName("Intensity")]
    [InspectorOrder(11)]
    internal float intensity = 0.8f;

    [SerializeField]
    [InspectorName("Scatter")]
    [InspectorOrder(12)]
    [Range(0.0f, 1.0f)]
    internal float scatter = 0.7f;

    [SerializeField]
    [InspectorName("Max Iterations")]
    [InspectorOrder(13)]
    [EndGroup]
    internal int max_iterations = 6;

    public float Threshold
    {
        get => threshold;
        set => threshold = value;
    }
    public float Intensity
    {
        get => intensity;
        set => intensity = value;
    }
    public float Scatter
    {
        get => scatter;
        set => scatter = value;
    }
    public int MaxIterations
    {
        get => max_iterations;
        set => max_iterations = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Bloom;
    public override string DisplayName => "Bloom";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(threshold), Threshold),
            Setting(nameof(intensity), Intensity),
            Setting(nameof(scatter), Scatter),
            Setting(nameof(max_iterations), MaxIterations),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Threshold) || Threshold < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(threshold), "must be finite and non-negative.");
        if (!IsFinite(Intensity) || Intensity < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(intensity), "must be finite and non-negative.");
        if (!IsFinite(Scatter) || Scatter < 0.0f || Scatter > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(scatter), "must be finite and between 0 and 1.");
        if (MaxIterations < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_iterations), "must be at least 1.");
    }
}

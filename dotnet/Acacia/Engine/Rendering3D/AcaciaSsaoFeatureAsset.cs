#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaSsaoFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("SSAO")]
    [InspectorName("Radius")]
    [InspectorOrder(10)]
    internal float radius = 0.5f;

    [SerializeField]
    [InspectorName("Bias")]
    [InspectorOrder(11)]
    internal float bias = 0.025f;

    [SerializeField]
    [InspectorName("Sample Count")]
    [InspectorOrder(12)]
    [EndGroup]
    internal int sample_count = 32;

    public float Radius
    {
        get => radius;
        set => radius = value;
    }
    public float Bias
    {
        get => bias;
        set => bias = value;
    }
    public int SampleCount
    {
        get => sample_count;
        set => sample_count = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Ssao;
    public override string DisplayName => "SSAO";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(radius), Radius),
            Setting(nameof(bias), Bias),
            Setting(nameof(sample_count), SampleCount),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Radius) || Radius < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(radius), "must be finite and non-negative.");
        if (!IsFinite(Bias) || Bias < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(bias), "must be finite and non-negative.");
        if (SampleCount < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(sample_count), "must be non-negative.");
    }
}

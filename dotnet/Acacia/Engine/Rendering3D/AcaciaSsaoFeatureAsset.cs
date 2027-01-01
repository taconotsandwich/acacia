#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.ssaofeature")]
public sealed class AcaciaSsaoFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("SSAO")]
    [InspectorName("Radius")]
    [InspectorOrder(10)]
    private float _radius = 0.5f;

    [SerializeField]
    [InspectorName("Bias")]
    [InspectorOrder(11)]
    private float _bias = 0.025f;

    [SerializeField]
    [InspectorName("Sample Count")]
    [InspectorOrder(12)]
    [EndGroup]
    private int _sampleCount = 32;

    public float Radius
    {
        get => _radius;
        set => _radius = value;
    }
    public float Bias
    {
        get => _bias;
        set => _bias = value;
    }
    public int SampleCount
    {
        get => _sampleCount;
        set => _sampleCount = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Ssao;
    public override string DisplayName => "SSAO";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_radius), Radius),
            Setting(nameof(_bias), Bias),
            Setting(nameof(_sampleCount), SampleCount),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Radius) || Radius < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_radius), "must be finite and non-negative.");
        if (!IsFinite(Bias) || Bias < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_bias), "must be finite and non-negative.");
        if (SampleCount < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(_sampleCount), "must be non-negative.");
    }
}

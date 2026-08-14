#nullable enable
namespace Acacia.Engine.Rendering;

public sealed class AcaciaBloomFeature : AcaciaRendererFeatureAsset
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

    public float Threshold { get => threshold; set => threshold = value; }
    public float Intensity { get => intensity; set => intensity = value; }
    public float Scatter { get => scatter; set => scatter = value; }
    public int MaxIterations { get => max_iterations; set => max_iterations = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Bloom;
    public override string DisplayName => "Bloom";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(threshold), Threshold),
            Setting(nameof(intensity), Intensity),
            Setting(nameof(scatter), Scatter),
            Setting(nameof(max_iterations), MaxIterations),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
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

public sealed class AcaciaColorGradingFeature : AcaciaRendererFeatureAsset
{
    [SerializeField]
    [Group("Color Grading")]
    [InspectorName("Mode")]
    [InspectorOrder(10)]
    internal AcaciaColorGradingMode mode = AcaciaColorGradingMode.Simple;
    [SerializeField]
    [InspectorName("Post Exposure")]
    [InspectorOrder(11)]
    internal float post_exposure = 0.0f;
    [SerializeField]
    [InspectorName("Contrast")]
    [InspectorOrder(12)]
    internal float contrast = 1.0f;
    [SerializeField]
    [InspectorName("Saturation")]
    [InspectorOrder(13)]
    internal float saturation = 1.0f;
    [SerializeField]
    [InspectorName("Temperature")]
    [InspectorOrder(14)]
    internal float temperature = 0.0f;
    [SerializeField]
    [InspectorName("Tint")]
    [InspectorOrder(15)]
    internal float tint = 0.0f;
    [SerializeField]
    [InspectorName("LUT")]
    [InspectorOrder(16)]
    [EndGroup]
    internal string lut = "";

    public AcaciaColorGradingMode Mode
    {
        get => mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            mode = value;
        }
    }
    public float PostExposure { get => post_exposure; set => post_exposure = value; }
    public float Contrast { get => contrast; set => contrast = value; }
    public float Saturation { get => saturation; set => saturation = value; }
    public float Temperature { get => temperature; set => temperature = value; }
    public float Tint { get => tint; set => tint = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.ColorGrading;
    public override string DisplayName => "Color Grading";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(mode), (int)Mode),
            Setting(nameof(post_exposure), PostExposure),
            Setting(nameof(contrast), Contrast),
            Setting(nameof(saturation), Saturation),
            Setting(nameof(temperature), Temperature),
            Setting(nameof(tint), Tint),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        switch (Mode)
        {
            case AcaciaColorGradingMode.Off:
            case AcaciaColorGradingMode.Simple:
                break;
            default:
                AddInvalidSetting(assetId, diagnostics, nameof(mode), "must be Off or Simple.");
                break;
        }
        if (!string.IsNullOrWhiteSpace(lut))
            AddUnsupportedSetting(assetId, diagnostics, nameof(lut), "LUT texture color grading is not supported by the Acacia render pipeline.");
        if (!IsFinite(PostExposure))
            AddInvalidSetting(assetId, diagnostics, nameof(post_exposure), "must be finite.");
        if (!IsFinite(Contrast))
            AddInvalidSetting(assetId, diagnostics, nameof(contrast), "must be finite.");
        if (!IsFinite(Saturation))
            AddInvalidSetting(assetId, diagnostics, nameof(saturation), "must be finite.");
        if (!IsFinite(Temperature))
            AddInvalidSetting(assetId, diagnostics, nameof(temperature), "must be finite.");
        if (!IsFinite(Tint))
            AddInvalidSetting(assetId, diagnostics, nameof(tint), "must be finite.");
    }
}

public sealed class AcaciaTonemapFeature : AcaciaRendererFeatureAsset
{
    [SerializeField]
    [Group("Tonemap")]
    [InspectorName("Exposure")]
    [InspectorOrder(10)]
    internal float exposure = 1.0f;
    [SerializeField]
    [InspectorName("Contrast")]
    [InspectorOrder(11)]
    [EndGroup]
    internal float contrast = 1.0f;

    public float Exposure { get => exposure; set => exposure = value; }
    public float Contrast { get => contrast; set => contrast = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Tonemap;
    public override string DisplayName => "Tonemap";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(exposure), Exposure),
            Setting(nameof(contrast), Contrast),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Exposure) || Exposure < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(exposure), "must be finite and non-negative.");
        if (!IsFinite(Contrast) || Contrast < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(contrast), "must be finite and non-negative.");
    }
}

public sealed class AcaciaAntiAliasingFeature : AcaciaRendererFeatureAsset
{
    [SerializeField]
    [Group("Anti-Aliasing")]
    [InspectorName("Mode")]
    [InspectorOrder(10)]
    internal AcaciaAntiAliasingMode mode = AcaciaAntiAliasingMode.Fxaa;
    [SerializeField]
    [InspectorName("Quality")]
    [InspectorOrder(11)]
    internal int quality = 2;
    [SerializeField]
    [InspectorName("Sharpness")]
    [InspectorOrder(12)]
    [EndGroup]
    internal float sharpness = 0.2f;

    public AcaciaAntiAliasingMode Mode
    {
        get => mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            mode = value;
        }
    }
    public int Quality { get => quality; set => quality = value; }
    public float Sharpness { get => sharpness; set => sharpness = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.AntiAliasing;
    public override string DisplayName => "Anti-Aliasing";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(mode), (int)Mode),
            Setting(nameof(quality), Quality),
            Setting(nameof(sharpness), Sharpness),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        switch (Mode)
        {
            case AcaciaAntiAliasingMode.None:
            case AcaciaAntiAliasingMode.Fxaa:
                break;
            default:
                AddInvalidSetting(assetId, diagnostics, nameof(mode), "must be None or Fxaa.");
                break;
        }
        if (Quality < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(quality), "must be non-negative.");
        if (!IsFinite(Sharpness) || Sharpness < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(sharpness), "must be finite and non-negative.");
    }
}

public sealed class AcaciaCompositeFeature : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Composite;
    public override string DisplayName => "Composite";
}

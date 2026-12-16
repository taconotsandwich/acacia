#nullable enable
namespace Acacia.Engine.Rendering;

public sealed class AcaciaColorGradingFeatureAsset : AcaciaRenderFeatureAsset
{
    [SerializeField]
    [Group("Color Grading")]
    [InspectorName("Mode")]
    [InspectorOrder(10)]
    internal ColorGradingMode mode = ColorGradingMode.Simple;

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

    public ColorGradingMode Mode
    {
        get => mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            mode = value;
        }
    }
    public float PostExposure
    {
        get => post_exposure;
        set => post_exposure = value;
    }
    public float Contrast
    {
        get => contrast;
        set => contrast = value;
    }
    public float Saturation
    {
        get => saturation;
        set => saturation = value;
    }
    public float Temperature
    {
        get => temperature;
        set => temperature = value;
    }
    public float Tint
    {
        get => tint;
        set => tint = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.ColorGrading;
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

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        switch (Mode)
        {
            case ColorGradingMode.Off:
            case ColorGradingMode.Simple:
                break;
            default:
                AddInvalidSetting(assetId, diagnostics, nameof(mode), "must be Off or Simple.");
                break;
        }
        if (!string.IsNullOrWhiteSpace(lut))
            AddUnsupportedSetting(
                assetId,
                diagnostics,
                nameof(lut),
                "LUT texture color grading is not supported by the Acacia render pipeline."
            );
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

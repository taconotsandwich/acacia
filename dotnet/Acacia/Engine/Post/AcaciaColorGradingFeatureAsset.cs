#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Post;

[NoRustTwin("Authoring render feature asset; runtime adjustments use CameraRenderOverrides and Zone overrides.")]
[AssetCatalogType("acacia.post.colorgradingfeature")]
public sealed class AcaciaColorGradingFeatureAsset : AcaciaRenderFeatureAsset
{
    [SerializeField]
    [Group("Color Grading")]
    [InspectorName("Mode")]
    [InspectorOrder(10)]
    private ColorGradingMode _mode = ColorGradingMode.Simple;

    [SerializeField]
    [InspectorName("Post Exposure")]
    [InspectorOrder(11)]
    private float _postExposure = 0.0f;

    [SerializeField]
    [InspectorName("Contrast")]
    [InspectorOrder(12)]
    private float _contrast = 1.0f;

    [SerializeField]
    [InspectorName("Saturation")]
    [InspectorOrder(13)]
    private float _saturation = 1.0f;

    [SerializeField]
    [InspectorName("Temperature")]
    [InspectorOrder(14)]
    private float _temperature = 0.0f;

    [SerializeField]
    [InspectorName("Tint")]
    [InspectorOrder(15)]
    private float _tint = 0.0f;

    [SerializeField]
    [InspectorName("LUT")]
    [InspectorOrder(16)]
    [EndGroup]
    private string _lut = "";

    public ColorGradingMode Mode
    {
        get => _mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _mode = value;
        }
    }
    public float PostExposure
    {
        get => _postExposure;
        set => _postExposure = value;
    }
    public float Contrast
    {
        get => _contrast;
        set => _contrast = value;
    }
    public float Saturation
    {
        get => _saturation;
        set => _saturation = value;
    }
    public float Temperature
    {
        get => _temperature;
        set => _temperature = value;
    }
    public float Tint
    {
        get => _tint;
        set => _tint = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.ColorGrading;
    public override string DisplayName => "Color Grading";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_mode), (int)Mode),
            Setting(nameof(_postExposure), PostExposure),
            Setting(nameof(_contrast), Contrast),
            Setting(nameof(_saturation), Saturation),
            Setting(nameof(_temperature), Temperature),
            Setting(nameof(_tint), Tint),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!string.IsNullOrWhiteSpace(_lut))
            AddUnsupportedSetting(
                assetId,
                diagnostics,
                nameof(_lut),
                "LUT texture color grading is not supported by the Acacia render pipeline."
            );
        if (!IsFinite(PostExposure))
            AddInvalidSetting(assetId, diagnostics, nameof(_postExposure), "must be finite.");
        if (!IsFinite(Contrast))
            AddInvalidSetting(assetId, diagnostics, nameof(_contrast), "must be finite.");
        if (!IsFinite(Saturation))
            AddInvalidSetting(assetId, diagnostics, nameof(_saturation), "must be finite.");
        if (!IsFinite(Temperature))
            AddInvalidSetting(assetId, diagnostics, nameof(_temperature), "must be finite.");
        if (!IsFinite(Tint))
            AddInvalidSetting(assetId, diagnostics, nameof(_tint), "must be finite.");
    }
}

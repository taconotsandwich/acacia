#nullable enable
namespace Acacia.Engine.Rendering;

public sealed class AcaciaAntiAliasingFeatureAsset : AcaciaRenderFeatureAsset
{
    [SerializeField]
    [Group("Anti-Aliasing")]
    [InspectorName("Mode")]
    [InspectorOrder(10)]
    internal AntiAliasingMode mode = AntiAliasingMode.Fxaa;

    [SerializeField]
    [InspectorName("Quality")]
    [InspectorOrder(11)]
    internal int quality = 2;

    [SerializeField]
    [InspectorName("Sharpness")]
    [InspectorOrder(12)]
    [EndGroup]
    internal float sharpness = 0.2f;

    public AntiAliasingMode Mode
    {
        get => mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            mode = value;
        }
    }
    public int Quality
    {
        get => quality;
        set => quality = value;
    }
    public float Sharpness
    {
        get => sharpness;
        set => sharpness = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.AntiAliasing;
    public override string DisplayName => "Anti-Aliasing";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(mode), (int)Mode),
            Setting(nameof(quality), Quality),
            Setting(nameof(sharpness), Sharpness),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        switch (Mode)
        {
            case AntiAliasingMode.None:
            case AntiAliasingMode.Fxaa:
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

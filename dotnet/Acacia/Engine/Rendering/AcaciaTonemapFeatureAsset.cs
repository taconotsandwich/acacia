#nullable enable
namespace Acacia.Engine.Rendering;

public sealed class AcaciaTonemapFeatureAsset : AcaciaRendererFeatureAsset
{
    [SerializeField]
    [Group("Tonemap")]
    [InspectorName("Contrast")]
    [InspectorOrder(10)]
    [EndGroup]
    internal float contrast = 1.0f;

    public float Contrast { get => contrast; set => contrast = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Tonemap;
    public override string DisplayName => "Tonemap";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(contrast), Contrast),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Contrast) || Contrast < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(contrast), "must be finite and non-negative.");
    }
}

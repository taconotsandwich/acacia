#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Post;

[NoRustTwin(
    "Authoring render feature asset; runtime adjustments use AntiAliasing, CameraRenderOverrides, and Zone overrides."
)]
[AssetCatalogType("acacia.post.antialiasingfeature")]
public sealed class AcaciaAntiAliasingFeatureAsset : AcaciaRenderFeatureAsset
{
    [SerializeField]
    [Group("Anti-Aliasing")]
    [InspectorName("Mode")]
    [InspectorOrder(10)]
    private AntiAliasingMode _mode = AntiAliasingMode.Fxaa;

    [SerializeField]
    [InspectorName("Quality")]
    [InspectorOrder(11)]
    private int _quality = 2;

    [SerializeField]
    [InspectorName("Sharpness")]
    [InspectorOrder(12)]
    [EndGroup]
    private float _sharpness = 0.2f;

    public AntiAliasingMode Mode
    {
        get => _mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _mode = value;
        }
    }
    public int Quality
    {
        get => _quality;
        set => _quality = value;
    }
    public float Sharpness
    {
        get => _sharpness;
        set => _sharpness = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.AntiAliasing;
    public override string DisplayName => "Anti-Aliasing";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_mode), (int)Mode),
            Setting(nameof(_quality), Quality),
            Setting(nameof(_sharpness), Sharpness),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (Quality < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(_quality), "must be non-negative.");
        if (!IsFinite(Sharpness) || Sharpness < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_sharpness), "must be finite and non-negative.");
    }
}

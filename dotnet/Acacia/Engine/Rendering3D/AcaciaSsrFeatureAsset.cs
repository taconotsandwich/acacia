#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[AssetCatalogType("acacia.render3d.ssrfeature")]
internal sealed class AcaciaSsrFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("SSR")]
    [InspectorName("Max Steps")]
    [InspectorOrder(10)]
    private int _maxSteps = 64;

    [SerializeField]
    [InspectorName("Thickness")]
    [InspectorOrder(11)]
    private float _thickness = 0.1f;

    [SerializeField]
    [InspectorName("Max Distance")]
    [InspectorOrder(12)]
    [EndGroup]
    private float _maxDistance = 100.0f;

    public int MaxSteps
    {
        get => _maxSteps;
        set => _maxSteps = value;
    }
    public float Thickness
    {
        get => _thickness;
        set => _thickness = value;
    }
    public float MaxDistance
    {
        get => _maxDistance;
        set => _maxDistance = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Ssr;
    public override string DisplayName => "Screen-Space Reflections";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_maxSteps), MaxSteps),
            Setting(nameof(_thickness), Thickness),
            Setting(nameof(_maxDistance), MaxDistance),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxSteps < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxSteps), "must be non-negative.");
        if (!IsFinite(Thickness) || Thickness < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_thickness), "must be finite and non-negative.");
        if (!IsFinite(MaxDistance) || MaxDistance <= 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxDistance), "must be finite and greater than zero.");
    }
}

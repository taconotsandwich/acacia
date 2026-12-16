#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

internal sealed class AcaciaSsrFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("SSR")]
    [InspectorName("Max Steps")]
    [InspectorOrder(10)]
    internal int max_steps = 64;

    [SerializeField]
    [InspectorName("Thickness")]
    [InspectorOrder(11)]
    internal float thickness = 0.1f;

    [SerializeField]
    [InspectorName("Max Distance")]
    [InspectorOrder(12)]
    [EndGroup]
    internal float max_distance = 100.0f;

    public int MaxSteps
    {
        get => max_steps;
        set => max_steps = value;
    }
    public float Thickness
    {
        get => thickness;
        set => thickness = value;
    }
    public float MaxDistance
    {
        get => max_distance;
        set => max_distance = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Ssr;
    public override string DisplayName => "Screen-Space Reflections";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_steps), MaxSteps),
            Setting(nameof(thickness), Thickness),
            Setting(nameof(max_distance), MaxDistance),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxSteps < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(max_steps), "must be non-negative.");
        if (!IsFinite(Thickness) || Thickness < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(thickness), "must be finite and non-negative.");
        if (!IsFinite(MaxDistance) || MaxDistance <= 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(max_distance), "must be finite and greater than zero.");
    }
}

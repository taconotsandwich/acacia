#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaContactShadowFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField, Group("Contact Shadows"), InspectorName("Length"), InspectorOrder(10)]
    internal float length = 0.5f;

    [SerializeField, InspectorName("Max Distance"), InspectorOrder(11)]
    internal float max_distance = 50.0f;

    [SerializeField, InspectorName("Steps"), InspectorOrder(12)]
    internal int steps = 16;

    [SerializeField, InspectorName("Thickness"), InspectorOrder(13)]
    internal float thickness = 0.1f;

    [SerializeField, InspectorName("Half Resolution"), InspectorOrder(14), EndGroup]
    internal bool half_resolution = true;

    public float Length
    {
        get => length;
        set => length = value;
    }
    public float MaxDistance
    {
        get => max_distance;
        set => max_distance = value;
    }
    public int Steps
    {
        get => steps;
        set => steps = value;
    }
    public float Thickness
    {
        get => thickness;
        set => thickness = value;
    }
    public bool HalfResolution
    {
        get => half_resolution;
        set => half_resolution = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.ContactShadow;
    public override string DisplayName => "Contact Shadows";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(length), Length),
            Setting(nameof(max_distance), MaxDistance),
            Setting(nameof(steps), Steps),
            Setting(nameof(thickness), Thickness),
            Setting(nameof(half_resolution), HalfResolution),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Length) || Length < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(length), "must be finite and non-negative.");
        if (!IsFinite(MaxDistance) || MaxDistance < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(max_distance), "must be finite and non-negative.");
        if (!IsFinite(Thickness) || Thickness < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(thickness), "must be finite and non-negative.");
        if (Steps < 1 || Steps > 64)
            AddInvalidSetting(assetId, diagnostics, nameof(steps), "must be between 1 and 64.");
    }
}

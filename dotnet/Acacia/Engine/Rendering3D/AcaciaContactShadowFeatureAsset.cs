#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.contactshadowfeature")]
public sealed class AcaciaContactShadowFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField, Group("Contact Shadows"), InspectorName("Length"), InspectorOrder(10)]
    private float _length = 0.5f;

    [SerializeField, InspectorName("Max Distance"), InspectorOrder(11)]
    private float _maxDistance = 50.0f;

    [SerializeField, InspectorName("Steps"), InspectorOrder(12)]
    private int _steps = 16;

    [SerializeField, InspectorName("Thickness"), InspectorOrder(13)]
    private float _thickness = 0.1f;

    [SerializeField, InspectorName("Half Resolution"), InspectorOrder(14), EndGroup]
    private bool _halfResolution = true;

    public float Length
    {
        get => _length;
        set => _length = value;
    }
    public float MaxDistance
    {
        get => _maxDistance;
        set => _maxDistance = value;
    }
    public int Steps
    {
        get => _steps;
        set => _steps = value;
    }
    public float Thickness
    {
        get => _thickness;
        set => _thickness = value;
    }
    public bool HalfResolution
    {
        get => _halfResolution;
        set => _halfResolution = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.ContactShadow;
    public override string DisplayName => "Contact Shadows";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_length), Length),
            Setting(nameof(_maxDistance), MaxDistance),
            Setting(nameof(_steps), Steps),
            Setting(nameof(_thickness), Thickness),
            Setting(nameof(_halfResolution), HalfResolution),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Length) || Length < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_length), "must be finite and non-negative.");
        if (!IsFinite(MaxDistance) || MaxDistance < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxDistance), "must be finite and non-negative.");
        if (!IsFinite(Thickness) || Thickness < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_thickness), "must be finite and non-negative.");
        if (Steps < 1 || Steps > 64)
            AddInvalidSetting(assetId, diagnostics, nameof(_steps), "must be between 1 and 64.");
    }
}

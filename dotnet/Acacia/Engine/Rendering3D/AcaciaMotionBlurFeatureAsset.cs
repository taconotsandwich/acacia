#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>Reconstructs blur from camera and object motion for cameras that enable it.</summary>
[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.motionblurfeature")]
public sealed class AcaciaMotionBlurFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField, Group("Motion Blur"), InspectorName("Amount"), InspectorOrder(10), Range(0.0f, 1.0f)]
    private float _amount = 0.5f;

    [SerializeField, InspectorName("Max Blur Radius"), InspectorOrder(11), Range(0.0f, 0.1f)]
    private float _maxBlurRadius = 0.05f;

    [SerializeField, InspectorName("Sample Count"), InspectorOrder(12), Range(4.0f, 64.0f), EndGroup]
    private int _sampleCount = 16;

    /// <summary>Fraction of the frame's displacement covered by blur, independent of shutter time.</summary>
    public float Amount
    {
        get => _amount;
        set => _amount = value;
    }

    /// <summary>Largest blur radius as a fraction of view height.</summary>
    public float MaxBlurRadius
    {
        get => _maxBlurRadius;
        set => _maxBlurRadius = value;
    }
    public int SampleCount
    {
        get => _sampleCount;
        set => _sampleCount = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.MotionBlur;
    public override string DisplayName => "Motion Blur";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_amount), Amount),
            Setting(nameof(_maxBlurRadius), MaxBlurRadius),
            Setting(nameof(_sampleCount), SampleCount),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Amount) || Amount < 0.0f || Amount > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_amount), "must be finite and between 0 and 1.");
        if (!IsFinite(MaxBlurRadius) || MaxBlurRadius < 0.0f || MaxBlurRadius > 0.1f)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxBlurRadius), "must be finite and between 0 and 0.1.");
        if (SampleCount < 4 || SampleCount > 64)
            AddInvalidSetting(assetId, diagnostics, nameof(_sampleCount), "must be between 4 and 64.");
    }
}

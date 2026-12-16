#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>Reconstructs blur from camera and object motion for cameras that enable it.</summary>
public sealed class AcaciaMotionBlurFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField, Group("Motion Blur"), InspectorName("Amount"), InspectorOrder(10), Range(0.0f, 1.0f)]
    internal float amount = 0.5f;

    [SerializeField, InspectorName("Max Blur Radius"), InspectorOrder(11), Range(0.0f, 0.1f)]
    internal float max_blur_radius = 0.05f;

    [SerializeField, InspectorName("Sample Count"), InspectorOrder(12), Range(4.0f, 64.0f), EndGroup]
    internal int sample_count = 16;

    /// <summary>Fraction of the frame's displacement covered by blur, independent of shutter time.</summary>
    public float Amount
    {
        get => amount;
        set => amount = value;
    }

    /// <summary>Largest blur radius as a fraction of view height.</summary>
    public float MaxBlurRadius
    {
        get => max_blur_radius;
        set => max_blur_radius = value;
    }
    public int SampleCount
    {
        get => sample_count;
        set => sample_count = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.MotionBlur;
    public override string DisplayName => "Motion Blur";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(amount), Amount),
            Setting(nameof(max_blur_radius), MaxBlurRadius),
            Setting(nameof(sample_count), SampleCount),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Amount) || Amount < 0.0f || Amount > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(amount), "must be finite and between 0 and 1.");
        if (!IsFinite(MaxBlurRadius) || MaxBlurRadius < 0.0f || MaxBlurRadius > 0.1f)
            AddInvalidSetting(assetId, diagnostics, nameof(max_blur_radius), "must be finite and between 0 and 0.1.");
        if (SampleCount < 4 || SampleCount > 64)
            AddInvalidSetting(assetId, diagnostics, nameof(sample_count), "must be between 4 and 64.");
    }
}

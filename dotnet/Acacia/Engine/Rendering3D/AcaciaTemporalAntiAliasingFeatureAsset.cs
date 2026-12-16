#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Resolves each 3D view's scene colour over frames: every frame draws the scene through a
/// sub-pixel jitter and blends it into the view's history, which follows the motion of the
/// camera and of each object.
/// </summary>
public sealed class AcaciaTemporalAntiAliasingFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("Temporal Anti-Aliasing")]
    [InspectorName("Quality")]
    [InspectorOrder(10)]
    internal TemporalAntiAliasingQuality quality = TemporalAntiAliasingQuality.Medium;

    [SerializeField]
    [InspectorName("Sharpness")]
    [InspectorOrder(11)]
    [Range(0.0f, 1.0f)]
    internal float sharpness = 0.0f;

    [SerializeField]
    [InspectorName("Current Frame Weight")]
    [InspectorOrder(12)]
    [Range(0.01f, 1.0f)]
    internal float current_frame_weight = 0.1f;

    [SerializeField]
    [InspectorName("Anti-Flicker")]
    [InspectorOrder(13)]
    [Range(0.0f, 1.0f)]
    [EndGroup]
    internal float anti_flicker = 0.5f;

    public TemporalAntiAliasingQuality Quality
    {
        get => quality;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            quality = value;
        }
    }

    /// <summary>How much the resolve sharpens the colour it rebuilds each frame. Between 0 and 1.</summary>
    public float Sharpness
    {
        get => sharpness;
        set => sharpness = value;
    }

    /// <summary>
    /// The share of each frame in the blend: lower is smoother and slower to follow change.
    /// Between 0.01 and 1.
    /// </summary>
    public float CurrentFrameWeight
    {
        get => current_frame_weight;
        set => current_frame_weight = value;
    }

    /// <summary>How much bright samples are weighed down so they do not flicker. Between 0 and 1.</summary>
    public float AntiFlicker
    {
        get => anti_flicker;
        set => anti_flicker = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.TemporalAntiAliasing;
    public override string DisplayName => "Temporal Anti-Aliasing";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(quality), (int)Quality),
            Setting(nameof(sharpness), Sharpness),
            Setting(nameof(current_frame_weight), CurrentFrameWeight),
            Setting(nameof(anti_flicker), AntiFlicker),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!EnumGuards.IsDefined(Quality))
            AddInvalidSetting(assetId, diagnostics, nameof(quality), "must be Low, Medium, or High.");
        if (!IsFinite(Sharpness) || Sharpness < 0.0f || Sharpness > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(sharpness), "must be finite and between 0 and 1.");
        if (!IsFinite(CurrentFrameWeight) || CurrentFrameWeight < 0.01f || CurrentFrameWeight > 1.0f)
            AddInvalidSetting(
                assetId,
                diagnostics,
                nameof(current_frame_weight),
                "must be finite and between 0.01 and 1."
            );
        if (!IsFinite(AntiFlicker) || AntiFlicker < 0.0f || AntiFlicker > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(anti_flicker), "must be finite and between 0 and 1.");
    }
}

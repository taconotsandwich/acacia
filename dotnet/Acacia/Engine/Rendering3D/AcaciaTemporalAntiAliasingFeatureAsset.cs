#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Resolves each 3D view's scene colour over frames: every frame draws the scene through a
/// sub-pixel jitter and blends it into the view's history, which follows the motion of the
/// camera and of each object.
/// </summary>
[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.temporalantialiasingfeature")]
public sealed class AcaciaTemporalAntiAliasingFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("Temporal Anti-Aliasing")]
    [InspectorName("Quality")]
    [InspectorOrder(10)]
    private TemporalAntiAliasingQuality _quality = TemporalAntiAliasingQuality.Medium;

    [SerializeField]
    [InspectorName("Sharpness")]
    [InspectorOrder(11)]
    [Range(0.0f, 1.0f)]
    private float _sharpness = 0.0f;

    [SerializeField]
    [InspectorName("Current Frame Weight")]
    [InspectorOrder(12)]
    [Range(0.01f, 1.0f)]
    private float _currentFrameWeight = 0.1f;

    [SerializeField]
    [InspectorName("Anti-Flicker")]
    [InspectorOrder(13)]
    [Range(0.0f, 1.0f)]
    [EndGroup]
    private float _antiFlicker = 0.5f;

    public TemporalAntiAliasingQuality Quality
    {
        get => _quality;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _quality = value;
        }
    }

    /// <summary>How much the resolve sharpens the colour it rebuilds each frame. Between 0 and 1.</summary>
    public float Sharpness
    {
        get => _sharpness;
        set => _sharpness = value;
    }

    /// <summary>
    /// The share of each frame in the blend: lower is smoother and slower to follow change.
    /// Between 0.01 and 1.
    /// </summary>
    public float CurrentFrameWeight
    {
        get => _currentFrameWeight;
        set => _currentFrameWeight = value;
    }

    /// <summary>How much bright samples are weighed down so they do not flicker. Between 0 and 1.</summary>
    public float AntiFlicker
    {
        get => _antiFlicker;
        set => _antiFlicker = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.TemporalAntiAliasing;
    public override string DisplayName => "Temporal Anti-Aliasing";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_quality), (int)Quality),
            Setting(nameof(_sharpness), Sharpness),
            Setting(nameof(_currentFrameWeight), CurrentFrameWeight),
            Setting(nameof(_antiFlicker), AntiFlicker),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Sharpness) || Sharpness < 0.0f || Sharpness > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_sharpness), "must be finite and between 0 and 1.");
        if (!IsFinite(CurrentFrameWeight) || CurrentFrameWeight < 0.01f || CurrentFrameWeight > 1.0f)
            AddInvalidSetting(
                assetId,
                diagnostics,
                nameof(_currentFrameWeight),
                "must be finite and between 0.01 and 1."
            );
        if (!IsFinite(AntiFlicker) || AntiFlicker < 0.0f || AntiFlicker > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_antiFlicker), "must be finite and between 0 and 1.");
    }
}

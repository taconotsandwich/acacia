#nullable enable
using Acacia.Engine.Lighting3D;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
public sealed class AcaciaShadowFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("Shadow Cascades")]
    [InspectorName("Atlas Size")]
    [InspectorOrder(10)]
    private int _atlasSize = 2048;

    [SerializeField]
    [InspectorName("Cascade Count")]
    [InspectorOrder(11)]
    [Range(1.0f, 4.0f)]
    private int _cascadeCount = 4;

    [SerializeField]
    [InspectorName("Max Distance")]
    [InspectorOrder(12)]
    private float _maxDistance = 100.0f;

    [SerializeField]
    [Group("Bias")]
    [InspectorName("Depth Bias")]
    [InspectorOrder(20)]
    private float _depthBias = 0.005f;

    [SerializeField]
    [InspectorName("Slope Bias")]
    [InspectorOrder(21)]
    private float _slopeBias = 1.5f;

    [SerializeField]
    [InspectorName("Normal Bias")]
    [InspectorOrder(22)]
    private float _normalBias = 0.02f;

    [SerializeField]
    [InspectorName("Filter")]
    [InspectorOrder(23)]
    private ShadowFilter _filter = ShadowFilter.Pcf;

    [SerializeField]
    [InspectorName("Cascade Split Lambda")]
    [InspectorOrder(24)]
    [Range(0.0f, 1.0f)]
    private float _cascadeSplitLambda = 0.5f;

    [SerializeField]
    [Group("Quality")]
    [InspectorName("Quality")]
    [InspectorOrder(30)]
    [EndGroup]
    private ShadowQuality _quality = ShadowQuality.Medium;

    public int AtlasSize
    {
        get => _atlasSize;
        set => _atlasSize = value;
    }
    public int CascadeCount
    {
        get => _cascadeCount;
        set => _cascadeCount = value;
    }
    public float MaxDistance
    {
        get => _maxDistance;
        set => _maxDistance = value;
    }

    /// <summary>
    /// Constant depth bias to reduce shadow acne. For spot and point lights,
    /// this is a distance in metres along the map's forward axis subtracted
    /// before projection; for directional cascades (the sun) and area lights,
    /// it is a fraction of the normalized depth range subtracted after
    /// projection.
    /// </summary>
    public float DepthBias
    {
        get => _depthBias;
        set => _depthBias = value;
    }
    public float SlopeBias
    {
        get => _slopeBias;
        set => _slopeBias = value;
    }
    public float NormalBias
    {
        get => _normalBias;
        set => _normalBias = value;
    }
    public ShadowFilter Filter
    {
        get => _filter;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _filter = value;
        }
    }
    public float CascadeSplitLambda
    {
        get => _cascadeSplitLambda;
        set => _cascadeSplitLambda = value;
    }
    public ShadowQuality Quality
    {
        get => _quality;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _quality = value;
        }
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Shadow;
    public override string DisplayName => "Shadow Maps";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_atlasSize), AtlasSize),
            Setting(nameof(_cascadeCount), CascadeCount),
            Setting(nameof(_maxDistance), MaxDistance),
            Setting(nameof(_depthBias), DepthBias),
            Setting(nameof(_slopeBias), SlopeBias),
            Setting(nameof(_normalBias), NormalBias),
            Setting(nameof(_filter), (int)Filter),
            Setting(nameof(_cascadeSplitLambda), CascadeSplitLambda),
            Setting(nameof(_quality), (int)Quality),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (AtlasSize < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(_atlasSize), "must be at least 1.");
        if (CascadeCount < 1 || CascadeCount > 4)
            AddInvalidSetting(assetId, diagnostics, nameof(_cascadeCount), "must be between 1 and 4.");
        if (!IsFinite(MaxDistance) || MaxDistance <= 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxDistance), "must be finite and greater than zero.");
        if (!IsFinite(DepthBias) || DepthBias < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_depthBias), "must be finite and non-negative.");
        if (!IsFinite(SlopeBias) || SlopeBias < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_slopeBias), "must be finite and non-negative.");
        if (!IsFinite(NormalBias) || NormalBias < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_normalBias), "must be finite and non-negative.");
        if (!IsFinite(CascadeSplitLambda) || CascadeSplitLambda < 0.0f || CascadeSplitLambda > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(_cascadeSplitLambda), "must be finite and between 0 and 1.");
    }
}

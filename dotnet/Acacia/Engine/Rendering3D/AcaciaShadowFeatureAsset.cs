#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaShadowFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("Shadow Cascades")]
    [InspectorName("Atlas Size")]
    [InspectorOrder(10)]
    internal int atlas_size = 2048;

    [SerializeField]
    [InspectorName("Cascade Count")]
    [InspectorOrder(11)]
    [Range(1.0f, 4.0f)]
    internal int cascade_count = 4;

    [SerializeField]
    [InspectorName("Max Distance")]
    [InspectorOrder(12)]
    internal float max_distance = 100.0f;

    [SerializeField]
    [Group("Bias")]
    [InspectorName("Depth Bias")]
    [InspectorOrder(20)]
    internal float depth_bias = 0.005f;

    [SerializeField]
    [InspectorName("Slope Bias")]
    [InspectorOrder(21)]
    internal float slope_bias = 1.5f;

    [SerializeField]
    [InspectorName("Normal Bias")]
    [InspectorOrder(22)]
    internal float normal_bias = 0.02f;

    [SerializeField]
    [InspectorName("Filter")]
    [InspectorOrder(23)]
    internal ShadowFilter filter = ShadowFilter.Pcf;

    [SerializeField]
    [InspectorName("Cascade Split Lambda")]
    [InspectorOrder(24)]
    [Range(0.0f, 1.0f)]
    internal float cascade_split_lambda = 0.5f;

    [SerializeField]
    [Group("Quality")]
    [InspectorName("Quality")]
    [InspectorOrder(30)]
    [EndGroup]
    internal ShadowQuality quality = ShadowQuality.Medium;

    public int AtlasSize
    {
        get => atlas_size;
        set => atlas_size = value;
    }
    public int CascadeCount
    {
        get => cascade_count;
        set => cascade_count = value;
    }
    public float MaxDistance
    {
        get => max_distance;
        set => max_distance = value;
    }
    public float DepthBias
    {
        get => depth_bias;
        set => depth_bias = value;
    }
    public float SlopeBias
    {
        get => slope_bias;
        set => slope_bias = value;
    }
    public float NormalBias
    {
        get => normal_bias;
        set => normal_bias = value;
    }
    public ShadowFilter Filter
    {
        get => filter;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            filter = value;
        }
    }
    public float CascadeSplitLambda
    {
        get => cascade_split_lambda;
        set => cascade_split_lambda = value;
    }
    public ShadowQuality Quality
    {
        get => quality;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            quality = value;
        }
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Shadow;
    public override string DisplayName => "Shadow Maps";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(atlas_size), AtlasSize),
            Setting(nameof(cascade_count), CascadeCount),
            Setting(nameof(max_distance), MaxDistance),
            Setting(nameof(depth_bias), DepthBias),
            Setting(nameof(slope_bias), SlopeBias),
            Setting(nameof(normal_bias), NormalBias),
            Setting(nameof(filter), (int)Filter),
            Setting(nameof(cascade_split_lambda), CascadeSplitLambda),
            Setting(nameof(quality), (int)Quality),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (AtlasSize < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(atlas_size), "must be at least 1.");
        if (CascadeCount < 1 || CascadeCount > 4)
            AddInvalidSetting(assetId, diagnostics, nameof(cascade_count), "must be between 1 and 4.");
        if (!IsFinite(MaxDistance) || MaxDistance <= 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(max_distance), "must be finite and greater than zero.");
        if (!IsFinite(DepthBias) || DepthBias < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(depth_bias), "must be finite and non-negative.");
        if (!IsFinite(SlopeBias) || SlopeBias < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(slope_bias), "must be finite and non-negative.");
        if (!IsFinite(NormalBias) || NormalBias < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(normal_bias), "must be finite and non-negative.");
        if (!EnumGuards.IsDefined(Filter))
            AddInvalidSetting(assetId, diagnostics, nameof(filter), "must be Hard, Pcf, or Pcss.");
        if (!IsFinite(CascadeSplitLambda) || CascadeSplitLambda < 0.0f || CascadeSplitLambda > 1.0f)
            AddInvalidSetting(
                assetId,
                diagnostics,
                nameof(cascade_split_lambda),
                "must be finite and between 0 and 1."
            );
        if (!EnumGuards.IsDefined(Quality))
            AddInvalidSetting(assetId, diagnostics, nameof(quality), "must be Low, Medium, High, or Ultra.");
    }
}

#nullable enable
using System.Globalization;
using System.Text;

namespace Acacia.Engine;

public sealed class AcaciaShadowFeature : AcaciaRenderer3DFeatureAsset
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
    [InspectorName("Filter Radius")]
    [InspectorOrder(23)]
    [Range(0.0f, 2.0f)]
    internal int filter_radius = 1;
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
    internal AcaciaShadowQuality quality = AcaciaShadowQuality.Medium;

    public int AtlasSize { get => atlas_size; set => atlas_size = value; }
    public int CascadeCount { get => cascade_count; set => cascade_count = value; }
    public float MaxDistance { get => max_distance; set => max_distance = value; }
    public float DepthBias { get => depth_bias; set => depth_bias = value; }
    public float SlopeBias { get => slope_bias; set => slope_bias = value; }
    public float NormalBias { get => normal_bias; set => normal_bias = value; }
    public int FilterRadius { get => filter_radius; set => filter_radius = value; }
    public float CascadeSplitLambda { get => cascade_split_lambda; set => cascade_split_lambda = value; }
    public AcaciaShadowQuality Quality
    {
        get => quality;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            quality = value;
        }
    }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.ShadowCsm;
    public override string DisplayName => "Shadow CSM";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(atlas_size), AtlasSize),
            Setting(nameof(cascade_count), CascadeCount),
            Setting(nameof(max_distance), MaxDistance),
            Setting(nameof(depth_bias), DepthBias),
            Setting(nameof(slope_bias), SlopeBias),
            Setting(nameof(normal_bias), NormalBias),
            Setting(nameof(filter_radius), FilterRadius),
            Setting(nameof(cascade_split_lambda), CascadeSplitLambda),
            Setting(nameof(quality), (int)Quality),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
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
        if (FilterRadius < 0 || FilterRadius > 2)
            AddInvalidSetting(assetId, diagnostics, nameof(filter_radius), "must be between 0 and 2.");
        if (!IsFinite(CascadeSplitLambda) || CascadeSplitLambda < 0.0f || CascadeSplitLambda > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(cascade_split_lambda), "must be finite and between 0 and 1.");
        if (!Enum.IsDefined(typeof(AcaciaShadowQuality), Quality))
            AddInvalidSetting(assetId, diagnostics, nameof(quality), "must be Low, Medium, High, or Ultra.");
    }
}

public sealed class AcaciaOpaqueFeature : AcaciaRenderer3DFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.OpaqueUnlit;
    public override string DisplayName => "Opaque";
}

public sealed class AcaciaTransparentFeature : AcaciaRenderer3DFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Transparent;
    public override string DisplayName => "Transparent";
}

public sealed class AcaciaForwardPlusLightingFeature : AcaciaRenderer3DFeatureAsset
{
    [SerializeField]
    [Group("Clustering")]
    [InspectorName("Tile Size")]
    [InspectorOrder(10)]
    internal int tile_size = 16;
    [SerializeField]
    [InspectorName("Z Clusters")]
    [InspectorOrder(11)]
    internal int cluster_count_z = 24;
    [SerializeField]
    [InspectorName("Max Lights Per Cluster")]
    [InspectorOrder(12)]
    [EndGroup]
    internal int max_lights_per_cluster = 64;

    public int TileSize { get => tile_size; set => tile_size = value; }
    public int ClusterCountZ { get => cluster_count_z; set => cluster_count_z = value; }
    public int MaxLightsPerCluster { get => max_lights_per_cluster; set => max_lights_per_cluster = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.ForwardPlusLighting;
    public override string DisplayName => "Forward Plus Lighting";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(tile_size), TileSize),
            Setting(nameof(cluster_count_z), ClusterCountZ),
            Setting(nameof(max_lights_per_cluster), MaxLightsPerCluster),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (TileSize < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(tile_size), "must be at least 1.");
        if (ClusterCountZ < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(cluster_count_z), "must be at least 1.");
        if (MaxLightsPerCluster < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_lights_per_cluster), "must be at least 1.");
    }
}

public sealed class AcaciaGBufferFeature : AcaciaRenderer3DFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.GBuffer;
    public override string DisplayName => "GBuffer";
}

public sealed class AcaciaDepthCopyFeature : AcaciaRenderer3DFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DepthCopy;
    public override string DisplayName => "Depth Copy";
}

public sealed class AcaciaDeferredLightingFeature : AcaciaRenderer3DFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DeferredLighting;
    public override string DisplayName => "Deferred Lighting";
}

public sealed class AcaciaDecalFeature : AcaciaRenderer3DFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Decals;
    public override string DisplayName => "Decals";
}

public sealed class AcaciaSsaoFeature : AcaciaRenderer3DFeatureAsset
{
    [SerializeField]
    [Group("SSAO")]
    [InspectorName("Radius")]
    [InspectorOrder(10)]
    internal float radius = 0.5f;
    [SerializeField]
    [InspectorName("Bias")]
    [InspectorOrder(11)]
    internal float bias = 0.025f;
    [SerializeField]
    [InspectorName("Sample Count")]
    [InspectorOrder(12)]
    [EndGroup]
    internal int sample_count = 32;

    public float Radius { get => radius; set => radius = value; }
    public float Bias { get => bias; set => bias = value; }
    public int SampleCount { get => sample_count; set => sample_count = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Ssao;
    public override string DisplayName => "SSAO";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(radius), Radius),
            Setting(nameof(bias), Bias),
            Setting(nameof(sample_count), SampleCount),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Radius) || Radius < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(radius), "must be finite and non-negative.");
        if (!IsFinite(Bias) || Bias < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(bias), "must be finite and non-negative.");
        if (SampleCount < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(sample_count), "must be non-negative.");
    }
}

internal sealed class AcaciaSsrFeature : AcaciaRenderer3DFeatureAsset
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

    public int MaxSteps { get => max_steps; set => max_steps = value; }
    public float Thickness { get => thickness; set => thickness = value; }
    public float MaxDistance { get => max_distance; set => max_distance = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Ssr;
    public override string DisplayName => "Screen-Space Reflections";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_steps), MaxSteps),
            Setting(nameof(thickness), Thickness),
            Setting(nameof(max_distance), MaxDistance),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxSteps < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(max_steps), "must be non-negative.");
        if (!IsFinite(Thickness) || Thickness < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(thickness), "must be finite and non-negative.");
        if (!IsFinite(MaxDistance) || MaxDistance <= 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(max_distance), "must be finite and greater than zero.");
    }
}

internal sealed class AcaciaVolumetricFeature : AcaciaRenderer3DFeatureAsset
{
    [SerializeField]
    [Group("Volume Grid")]
    [InspectorName("Grid Size X")]
    [InspectorOrder(10)]
    internal int grid_size_x = 160;
    [SerializeField]
    [InspectorName("Grid Size Y")]
    [InspectorOrder(11)]
    internal int grid_size_y = 90;
    [SerializeField]
    [InspectorName("Grid Size Z")]
    [InspectorOrder(12)]
    internal int grid_size_z = 64;
    [SerializeField]
    [Group("Scattering")]
    [InspectorName("Density")]
    [InspectorOrder(20)]
    internal float density = 0.02f;
    [SerializeField]
    [InspectorName("Scattering")]
    [InspectorOrder(21)]
    internal float scattering = 0.5f;
    [SerializeField]
    [InspectorName("Absorption")]
    [InspectorOrder(22)]
    [EndGroup]
    internal float absorption = 0.1f;

    public int GridSizeX { get => grid_size_x; set => grid_size_x = value; }
    public int GridSizeY { get => grid_size_y; set => grid_size_y = value; }
    public int GridSizeZ { get => grid_size_z; set => grid_size_z = value; }
    public float Density { get => density; set => density = value; }
    public float Scattering { get => scattering; set => scattering = value; }
    public float Absorption { get => absorption; set => absorption = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Volumetric;
    public override string DisplayName => "Volumetric Lighting";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(grid_size_x), GridSizeX),
            Setting(nameof(grid_size_y), GridSizeY),
            Setting(nameof(grid_size_z), GridSizeZ),
            Setting(nameof(density), Density),
            Setting(nameof(scattering), Scattering),
            Setting(nameof(absorption), Absorption),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (GridSizeX < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(grid_size_x), "must be non-negative.");
        if (GridSizeY < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(grid_size_y), "must be non-negative.");
        if (GridSizeZ < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(grid_size_z), "must be non-negative.");
        if (!IsFinite(Density) || Density < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(density), "must be finite and non-negative.");
        if (!IsFinite(Scattering) || Scattering < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(scattering), "must be finite and non-negative.");
        if (!IsFinite(Absorption) || Absorption < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(absorption), "must be finite and non-negative.");
    }
}

public sealed class AcaciaBloomFeature : AcaciaRendererFeatureAsset
{
    [SerializeField]
    [Group("Bloom")]
    [InspectorName("Threshold")]
    [InspectorOrder(10)]
    internal float threshold = 1.0f;
    [SerializeField]
    [InspectorName("Intensity")]
    [InspectorOrder(11)]
    internal float intensity = 0.8f;
    [SerializeField]
    [InspectorName("Scatter")]
    [InspectorOrder(12)]
    [Range(0.0f, 1.0f)]
    internal float scatter = 0.7f;
    [SerializeField]
    [InspectorName("Max Iterations")]
    [InspectorOrder(13)]
    [EndGroup]
    internal int max_iterations = 6;

    public float Threshold { get => threshold; set => threshold = value; }
    public float Intensity { get => intensity; set => intensity = value; }
    public float Scatter { get => scatter; set => scatter = value; }
    public int MaxIterations { get => max_iterations; set => max_iterations = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Bloom;
    public override string DisplayName => "Bloom";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(threshold), Threshold),
            Setting(nameof(intensity), Intensity),
            Setting(nameof(scatter), Scatter),
            Setting(nameof(max_iterations), MaxIterations),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Threshold) || Threshold < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(threshold), "must be finite and non-negative.");
        if (!IsFinite(Intensity) || Intensity < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(intensity), "must be finite and non-negative.");
        if (!IsFinite(Scatter) || Scatter < 0.0f || Scatter > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(scatter), "must be finite and between 0 and 1.");
        if (MaxIterations < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_iterations), "must be at least 1.");
    }
}

public sealed class AcaciaColorGradingFeature : AcaciaRendererFeatureAsset
{
    [SerializeField]
    [Group("Color Grading")]
    [InspectorName("Mode")]
    [InspectorOrder(10)]
    internal AcaciaColorGradingMode mode = AcaciaColorGradingMode.Simple;
    [SerializeField]
    [InspectorName("Post Exposure")]
    [InspectorOrder(11)]
    internal float post_exposure = 0.0f;
    [SerializeField]
    [InspectorName("Contrast")]
    [InspectorOrder(12)]
    internal float contrast = 1.0f;
    [SerializeField]
    [InspectorName("Saturation")]
    [InspectorOrder(13)]
    internal float saturation = 1.0f;
    [SerializeField]
    [InspectorName("Temperature")]
    [InspectorOrder(14)]
    internal float temperature = 0.0f;
    [SerializeField]
    [InspectorName("Tint")]
    [InspectorOrder(15)]
    internal float tint = 0.0f;
    [SerializeField]
    [InspectorName("LUT")]
    [InspectorOrder(16)]
    [EndGroup]
    internal string lut = "";

    public AcaciaColorGradingMode Mode
    {
        get => mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            mode = value;
        }
    }
    public float PostExposure { get => post_exposure; set => post_exposure = value; }
    public float Contrast { get => contrast; set => contrast = value; }
    public float Saturation { get => saturation; set => saturation = value; }
    public float Temperature { get => temperature; set => temperature = value; }
    public float Tint { get => tint; set => tint = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.ColorGrading;
    public override string DisplayName => "Color Grading";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(mode), (int)Mode),
            Setting(nameof(post_exposure), PostExposure),
            Setting(nameof(contrast), Contrast),
            Setting(nameof(saturation), Saturation),
            Setting(nameof(temperature), Temperature),
            Setting(nameof(tint), Tint),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        switch (Mode)
        {
            case AcaciaColorGradingMode.Off:
            case AcaciaColorGradingMode.Simple:
                break;
            default:
                AddInvalidSetting(assetId, diagnostics, nameof(mode), "must be Off or Simple.");
                break;
        }
        if (!string.IsNullOrWhiteSpace(lut))
            AddUnsupportedSetting(assetId, diagnostics, nameof(lut), "LUT texture color grading is not supported in ARP v1.");
        if (!IsFinite(PostExposure))
            AddInvalidSetting(assetId, diagnostics, nameof(post_exposure), "must be finite.");
        if (!IsFinite(Contrast))
            AddInvalidSetting(assetId, diagnostics, nameof(contrast), "must be finite.");
        if (!IsFinite(Saturation))
            AddInvalidSetting(assetId, diagnostics, nameof(saturation), "must be finite.");
        if (!IsFinite(Temperature))
            AddInvalidSetting(assetId, diagnostics, nameof(temperature), "must be finite.");
        if (!IsFinite(Tint))
            AddInvalidSetting(assetId, diagnostics, nameof(tint), "must be finite.");
    }
}

public sealed class AcaciaAntiAliasingFeature : AcaciaRendererFeatureAsset
{
    [SerializeField]
    [Group("Anti-Aliasing")]
    [InspectorName("Mode")]
    [InspectorOrder(10)]
    internal AcaciaAntiAliasingMode mode = AcaciaAntiAliasingMode.Fxaa;
    [SerializeField]
    [InspectorName("Quality")]
    [InspectorOrder(11)]
    internal int quality = 2;
    [SerializeField]
    [InspectorName("Sharpness")]
    [InspectorOrder(12)]
    [EndGroup]
    internal float sharpness = 0.2f;

    public AcaciaAntiAliasingMode Mode
    {
        get => mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            mode = value;
        }
    }
    public int Quality { get => quality; set => quality = value; }
    public float Sharpness { get => sharpness; set => sharpness = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.AntiAliasing;
    public override string DisplayName => "Anti-Aliasing";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(mode), (int)Mode),
            Setting(nameof(quality), Quality),
            Setting(nameof(sharpness), Sharpness),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        switch (Mode)
        {
            case AcaciaAntiAliasingMode.None:
            case AcaciaAntiAliasingMode.Fxaa:
                break;
            default:
                AddInvalidSetting(assetId, diagnostics, nameof(mode), "must be None or Fxaa.");
                break;
        }
        if (Quality < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(quality), "must be non-negative.");
        if (!IsFinite(Sharpness) || Sharpness < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(sharpness), "must be finite and non-negative.");
    }
}

#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public enum ShadowFilter
{
    Hard = 0,
    Pcf = 1,
    Pcss = 2,
}

public sealed class AcaciaShadowFeatureAsset : AcaciaRendererFeature3DAsset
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

    public int AtlasSize { get => atlas_size; set => atlas_size = value; }
    public int CascadeCount { get => cascade_count; set => cascade_count = value; }
    public float MaxDistance { get => max_distance; set => max_distance = value; }
    public float DepthBias { get => depth_bias; set => depth_bias = value; }
    public float SlopeBias { get => slope_bias; set => slope_bias = value; }
    public float NormalBias { get => normal_bias; set => normal_bias = value; }
    public ShadowFilter Filter
    {
        get => filter;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            filter = value;
        }
    }
    public float CascadeSplitLambda { get => cascade_split_lambda; set => cascade_split_lambda = value; }
    public ShadowQuality Quality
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
            Setting(nameof(filter), (int)Filter),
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
        if (!EnumGuards.IsDefined(Filter))
            AddInvalidSetting(assetId, diagnostics, nameof(filter), "must be Hard, Pcf, or Pcss.");
        if (!IsFinite(CascadeSplitLambda) || CascadeSplitLambda < 0.0f || CascadeSplitLambda > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(cascade_split_lambda), "must be finite and between 0 and 1.");
        if (!EnumGuards.IsDefined(Quality))
            AddInvalidSetting(assetId, diagnostics, nameof(quality), "must be Low, Medium, High, or Ultra.");
    }
}

public sealed class AcaciaOpaqueFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.OpaqueUnlit;
    public override string DisplayName => "Opaque";
}

public sealed class AcaciaTransparentFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Transparent;
    public override string DisplayName => "Transparent";
}

public sealed class AcaciaLightClustersFeatureAsset : AcaciaRendererFeature3DAsset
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

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.LightClusters;
    public override string DisplayName => "Light Clusters";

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

public sealed class AcaciaGBufferFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.GBuffer;
    public override string DisplayName => "GBuffer";
}

public sealed class AcaciaDepthCopyFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DepthCopy;
    public override string DisplayName => "Depth Copy";
}

public sealed class AcaciaDeferredLightingFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DeferredLighting;
    public override string DisplayName => "Deferred Lighting";
}

public sealed class AcaciaSubsurfaceFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Subsurface;
    public override string DisplayName => "Subsurface Scattering";
}

public sealed class AcaciaDecalFeatureAsset : AcaciaRendererFeature3DAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Decals;
    public override string DisplayName => "Decals";
}

public sealed class AcaciaSsaoFeatureAsset : AcaciaRendererFeature3DAsset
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

internal sealed class AcaciaSsrFeatureAsset : AcaciaRendererFeature3DAsset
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

/// <summary>
/// Blurs what lies off the plane a camera's lens focuses on, for the cameras whose
/// <see cref="Cameras3D.Camera3D.Effects"/> name <see cref="Cameras3D.CameraEffects.DepthOfField"/>.
/// </summary>
public sealed class AcaciaDepthOfFieldFeatureAsset : AcaciaRendererFeature3DAsset
{
    [SerializeField]
    [Group("Depth of Field")]
    [InspectorName("Max Blur Radius")]
    [InspectorOrder(10)]
    [Range(0.0f, 0.1f)]
    [EndGroup]
    internal float max_blur_radius = 0.015f;

    /// <summary>
    /// The largest blur drawn, as a radius over the view height. A lens that would blur
    /// more is held to this. Between 0 and 0.1.
    /// </summary>
    public float MaxBlurRadius { get => max_blur_radius; set => max_blur_radius = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DepthOfField;
    public override string DisplayName => "Depth of Field";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_blur_radius), MaxBlurRadius),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(MaxBlurRadius) || MaxBlurRadius < 0.0f || MaxBlurRadius > 0.1f)
            AddInvalidSetting(assetId, diagnostics, nameof(max_blur_radius), "must be finite and between 0 and 0.1.");
    }
}

/// <summary>
/// How closely <see cref="AcaciaTemporalAntiAliasingFeatureAsset"/> reads and holds a view's history.
/// </summary>
public enum TemporalAntiAliasingQuality
{
    /// <summary>One bilinear history tap, clamped to the colours around the pixel.</summary>
    Low,
    /// <summary>A bicubic history, clamped to the colours around the pixel.</summary>
    Medium,
    /// <summary>A bicubic history, clipped to the spread of the colours around the pixel.</summary>
    High,
}

/// <summary>
/// Resolves each 3D view's scene colour over frames: every frame draws the scene through a
/// sub-pixel jitter and blends it into the view's history, which follows the motion of the
/// camera and of each object.
/// </summary>
public sealed class AcaciaTemporalAntiAliasingFeatureAsset : AcaciaRendererFeature3DAsset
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
    public float Sharpness { get => sharpness; set => sharpness = value; }

    /// <summary>
    /// The share of each frame in the blend: lower is smoother and slower to follow change.
    /// Between 0.01 and 1.
    /// </summary>
    public float CurrentFrameWeight { get => current_frame_weight; set => current_frame_weight = value; }

    /// <summary>How much bright samples are weighed down so they do not flicker. Between 0 and 1.</summary>
    public float AntiFlicker { get => anti_flicker; set => anti_flicker = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.TemporalAntiAliasing;
    public override string DisplayName => "Temporal Anti-Aliasing";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(quality), (int)Quality),
            Setting(nameof(sharpness), Sharpness),
            Setting(nameof(current_frame_weight), CurrentFrameWeight),
            Setting(nameof(anti_flicker), AntiFlicker),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!EnumGuards.IsDefined(Quality))
            AddInvalidSetting(assetId, diagnostics, nameof(quality), "must be Low, Medium, or High.");
        if (!IsFinite(Sharpness) || Sharpness < 0.0f || Sharpness > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(sharpness), "must be finite and between 0 and 1.");
        if (!IsFinite(CurrentFrameWeight) || CurrentFrameWeight < 0.01f || CurrentFrameWeight > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(current_frame_weight), "must be finite and between 0.01 and 1.");
        if (!IsFinite(AntiFlicker) || AntiFlicker < 0.0f || AntiFlicker > 1.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(anti_flicker), "must be finite and between 0 and 1.");
    }
}

public enum SkyEnvironmentUpdate { OnChange, EveryFrame }
public enum CloudQuality { Reference, Low, Medium, High }

public sealed class AcaciaSkyFeatureAsset : AcaciaRendererFeature3DAsset
{
    [SerializeField]
    [Group("Atmosphere")]
    [InspectorName("Aerial Slices")]
    [InspectorOrder(10)]
    [Range(1.0f, 128.0f)]
    [EndGroup]
    internal int aerial_slices = 32;
    [SerializeField]
    [Group("Environment")]
    [InspectorName("Update")]
    [InspectorOrder(20)]
    [EndGroup]
    internal SkyEnvironmentUpdate environment_update = SkyEnvironmentUpdate.OnChange;
    [SerializeField]
    [Group("Clouds")]
    [InspectorName("Quality")]
    [InspectorOrder(30)]
    [EndGroup]
    internal CloudQuality clouds_quality = CloudQuality.Reference;

    public int AerialSlices
    {
        get => aerial_slices;
        set
        {
            if (value < 1 || value > 128)
                throw new ArgumentOutOfRangeException(nameof(value));
            aerial_slices = value;
        }
    }

    public SkyEnvironmentUpdate EnvironmentUpdate
    {
        get => environment_update;
        set { EnumGuards.ThrowIfUndefined(value, nameof(value)); environment_update = value; }
    }

    public CloudQuality CloudsQuality
    {
        get => clouds_quality;
        set { EnumGuards.ThrowIfUndefined(value, nameof(value)); clouds_quality = value; }
    }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Sky;
    public override string DisplayName => "Sky";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() => new[]
    {
        Setting(nameof(aerial_slices), AerialSlices),
        Setting(nameof(environment_update), (int)EnvironmentUpdate),
        Setting(nameof(clouds_quality), (int)CloudsQuality),
    };

    public override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (AerialSlices < 1 || AerialSlices > 128)
            AddInvalidSetting(assetId, diagnostics, nameof(aerial_slices), "must be between 1 and 128.");
        if (!EnumGuards.IsDefined(EnvironmentUpdate))
            AddInvalidSetting(assetId, diagnostics, nameof(environment_update), "must be OnChange or EveryFrame.");
        if (!EnumGuards.IsDefined(CloudsQuality))
            AddInvalidSetting(assetId, diagnostics, nameof(clouds_quality), "must be Reference, Low, Medium, or High.");
    }
}


internal sealed class AcaciaHizFeatureAsset : AcaciaRendererFeature3DAsset
{
    [SerializeField]
    [Group("Hi-Z")]
    [InspectorName("Max Mip Levels")]
    [InspectorOrder(10)]
    [EndGroup]
    internal int max_mip_levels = 10;

    public int MaxMipLevels { get => max_mip_levels; set => max_mip_levels = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.HizBuild;
    public override string DisplayName => "Hi-Z Build";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_mip_levels), MaxMipLevels),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxMipLevels < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_mip_levels), "must be at least 1.");
    }
}

internal sealed class AcaciaGpuCullFeatureAsset : AcaciaRendererFeature3DAsset
{
    [SerializeField]
    [Group("GPU Culling")]
    [InspectorName("Max Instances")]
    [InspectorOrder(10)]
    internal int max_instances = 100000;
    [SerializeField]
    [InspectorName("Occlusion Culling")]
    [InspectorOrder(11)]
    [EndGroup]
    internal bool occlusion_culling = true;

    public int MaxInstances { get => max_instances; set => max_instances = value; }
    public bool OcclusionCulling { get => occlusion_culling; set => occlusion_culling = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.GpuCull;
    public override string DisplayName => "GPU Culling";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_instances), MaxInstances),
            Setting(nameof(occlusion_culling), OcclusionCulling),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxInstances < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(max_instances), "must be non-negative.");
    }
}

public sealed class AcaciaIndirectDrawFeatureAsset : AcaciaRendererFeature3DAsset
{
    [SerializeField]
    [Group("Indirect Draw")]
    [InspectorName("Max Draws")]
    [InspectorOrder(10)]
    internal int max_draws = 100000;
    [SerializeField]
    [InspectorName("Compact Draws")]
    [InspectorOrder(11)]
    [EndGroup]
    internal bool compact_draws = true;

    public int MaxDraws { get => max_draws; set => max_draws = value; }
    public bool CompactDraws { get => compact_draws; set => compact_draws = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.IndirectDraw;
    public override string DisplayName => "Indirect Draw";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_draws), MaxDraws),
            Setting(nameof(compact_draws), CompactDraws),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxDraws < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_draws), "must be at least 1.");
    }
}

/// <summary>Skinned mesh draw path control. Disabled by default because skinned meshes render through the normal mesh passes.</summary>
internal sealed class AcaciaSkinnedMeshFeatureAsset : AcaciaRendererFeature3DAsset
{
    public AcaciaSkinnedMeshFeatureAsset()
    {
        enabled = false;
    }

    [SerializeField]
    [Group("Skinning")]
    [InspectorName("Max Bones Per Mesh")]
    [InspectorOrder(10)]
    internal int max_bones_per_mesh = 256;
    [SerializeField]
    [InspectorName("GPU Skinning")]
    [InspectorOrder(11)]
    [EndGroup]
    internal bool gpu_skinning = true;

    public int MaxBonesPerMesh { get => max_bones_per_mesh; set => max_bones_per_mesh = value; }
    public bool GpuSkinning { get => gpu_skinning; set => gpu_skinning = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.SkinnedMeshes;
    public override string DisplayName => "Skinned Meshes";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_bones_per_mesh), MaxBonesPerMesh),
            Setting(nameof(gpu_skinning), GpuSkinning),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxBonesPerMesh < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_bones_per_mesh), "must be at least 1.");
    }
}

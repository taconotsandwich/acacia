#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaShadowFeature : AcaciaRendererFeatureAsset3D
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

public sealed class AcaciaOpaqueFeature : AcaciaRendererFeatureAsset3D
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.OpaqueUnlit;
    public override string DisplayName => "Opaque";
}

public sealed class AcaciaTransparentFeature : AcaciaRendererFeatureAsset3D
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Transparent;
    public override string DisplayName => "Transparent";
}

public sealed class AcaciaForwardPlusLightingFeature : AcaciaRendererFeatureAsset3D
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

public sealed class AcaciaGBufferFeature : AcaciaRendererFeatureAsset3D
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.GBuffer;
    public override string DisplayName => "GBuffer";
}

public sealed class AcaciaDepthCopyFeature : AcaciaRendererFeatureAsset3D
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DepthCopy;
    public override string DisplayName => "Depth Copy";
}

public sealed class AcaciaDeferredLightingFeature : AcaciaRendererFeatureAsset3D
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DeferredLighting;
    public override string DisplayName => "Deferred Lighting";
}

public sealed class AcaciaDecalFeature : AcaciaRendererFeatureAsset3D
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Decals;
    public override string DisplayName => "Decals";
}

public sealed class AcaciaSsaoFeature : AcaciaRendererFeatureAsset3D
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

internal sealed class AcaciaSsrFeature : AcaciaRendererFeatureAsset3D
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

public sealed class AcaciaSkyboxFeature : AcaciaRendererFeatureAsset3D
{
    [SerializeField]
    [Group("Cubemap Faces")]
    [InspectorName("Face +X")]
    [InspectorOrder(10)]
    internal string face_px = "";
    [SerializeField]
    [InspectorName("Face -X")]
    [InspectorOrder(11)]
    internal string face_nx = "";
    [SerializeField]
    [InspectorName("Face +Y")]
    [InspectorOrder(12)]
    internal string face_py = "";
    [SerializeField]
    [InspectorName("Face -Y")]
    [InspectorOrder(13)]
    internal string face_ny = "";
    [SerializeField]
    [InspectorName("Face +Z")]
    [InspectorOrder(14)]
    internal string face_pz = "";
    [SerializeField]
    [InspectorName("Face -Z")]
    [InspectorOrder(15)]
    internal string face_nz = "";
    [SerializeField]
    [Group("Appearance")]
    [InspectorName("Intensity")]
    [InspectorOrder(20)]
    [EndGroup]
    internal float intensity = 1.0f;

    public string FacePx { get => face_px; set => face_px = value; }
    public string FaceNx { get => face_nx; set => face_nx = value; }
    public string FacePy { get => face_py; set => face_py = value; }
    public string FaceNy { get => face_ny; set => face_ny = value; }
    public string FacePz { get => face_pz; set => face_pz = value; }
    public string FaceNz { get => face_nz; set => face_nz = value; }
    public float Intensity { get => intensity; set => intensity = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Skybox;
    public override string DisplayName => "Skybox";

    private (string Key, string Value)[] Faces => new[]
    {
        (nameof(face_px), FacePx),
        (nameof(face_nx), FaceNx),
        (nameof(face_py), FacePy),
        (nameof(face_ny), FaceNy),
        (nameof(face_pz), FacePz),
        (nameof(face_nz), FaceNz),
    };

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings()
    {
        var settings = new List<AcaciaRenderFeatureSetting>
        {
            Setting(nameof(intensity), Intensity),
        };
        // Faces are all-or-none on the native side; a fully unset cubemap
        // keeps the skybox disabled, so emit no face settings at all then.
        if (Faces.Any(face => !string.IsNullOrEmpty(face.Value)))
        {
            foreach (var (key, value) in Faces)
                settings.Add(Setting(key, value ?? ""));
        }
        return settings;
    }

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Intensity) || Intensity < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(intensity), "must be finite and non-negative.");

        var faces = Faces;
        if (faces.Any(face => !string.IsNullOrEmpty(face.Value)))
        {
            foreach (var (key, value) in faces)
            {
                if (string.IsNullOrEmpty(value))
                    AddInvalidSetting(assetId, diagnostics, key, "all six cubemap faces must be set when any face is set.");
            }
        }
    }
}

internal sealed class AcaciaHizFeature : AcaciaRendererFeatureAsset3D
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

internal sealed class AcaciaGpuCullFeature : AcaciaRendererFeatureAsset3D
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

public sealed class AcaciaIndirectDrawFeature : AcaciaRendererFeatureAsset3D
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
internal sealed class AcaciaSkinnedMeshFeature : AcaciaRendererFeatureAsset3D
{
    public AcaciaSkinnedMeshFeature()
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

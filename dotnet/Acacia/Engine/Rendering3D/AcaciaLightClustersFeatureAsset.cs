#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaLightClustersFeatureAsset : AcaciaRenderFeature3DAsset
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

    public int TileSize
    {
        get => tile_size;
        set => tile_size = value;
    }
    public int ClusterCountZ
    {
        get => cluster_count_z;
        set => cluster_count_z = value;
    }
    public int MaxLightsPerCluster
    {
        get => max_lights_per_cluster;
        set => max_lights_per_cluster = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.LightClusters;
    public override string DisplayName => "Light Clusters";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(tile_size), TileSize),
            Setting(nameof(cluster_count_z), ClusterCountZ),
            Setting(nameof(max_lights_per_cluster), MaxLightsPerCluster),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (TileSize < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(tile_size), "must be at least 1.");
        if (ClusterCountZ < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(cluster_count_z), "must be at least 1.");
        if (MaxLightsPerCluster < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_lights_per_cluster), "must be at least 1.");
    }
}

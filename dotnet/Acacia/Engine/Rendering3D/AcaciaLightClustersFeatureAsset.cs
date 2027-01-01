#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.lightclustersfeature")]
public sealed class AcaciaLightClustersFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("Clustering")]
    [InspectorName("Tile Size")]
    [InspectorOrder(10)]
    private int _tileSize = 16;

    [SerializeField]
    [InspectorName("Z Clusters")]
    [InspectorOrder(11)]
    private int _clusterCountZ = 24;

    [SerializeField]
    [InspectorName("Max Lights Per Cluster")]
    [Tooltip(
        "Maximum lights stored per cluster (default 64). "
            + "Past the limit, directional lights are kept first, then the strongest local lights."
    )]
    [InspectorOrder(12)]
    [EndGroup]
    private int _maxLightsPerCluster = 64;

    public int TileSize
    {
        get => _tileSize;
        set => _tileSize = value;
    }
    public int ClusterCountZ
    {
        get => _clusterCountZ;
        set => _clusterCountZ = value;
    }

    /// <summary>
    /// Maximum lights stored per cluster (default 64). Past the limit, directional lights are kept first, then the
    /// strongest local lights.
    /// </summary>
    public int MaxLightsPerCluster
    {
        get => _maxLightsPerCluster;
        set => _maxLightsPerCluster = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.LightClusters;
    public override string DisplayName => "Light Clusters";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_tileSize), TileSize),
            Setting(nameof(_clusterCountZ), ClusterCountZ),
            Setting(nameof(_maxLightsPerCluster), MaxLightsPerCluster),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (TileSize < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(_tileSize), "must be at least 1.");
        if (ClusterCountZ < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(_clusterCountZ), "must be at least 1.");
        if (MaxLightsPerCluster < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxLightsPerCluster), "must be at least 1.");
    }
}

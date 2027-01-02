#nullable enable
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering3D;

[NoRustTwin("Authoring 3D renderer asset; the Rust AcaciaRenderer3D only types a camera's reference to it.")]
[AssetCatalogType(CatalogKey)]
public sealed class AcaciaRenderer3DAsset : AcaciaRendererAsset
{
    /// <summary>The <c>type</c> value of its <c>.acaciadata</c> documents.</summary>
    internal const string CatalogKey = "acacia.render.renderer3d";

    [SerializeField]
    [Group("Renderer")]
    [InspectorName("Rendering Path")]
    [InspectorOrder(0)]
    private RenderingPath _renderingPath = RenderingPath.Deferred;

    public RenderingPath RenderingPath
    {
        get => _renderingPath;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _renderingPath = value;
        }
    }

    protected override string RendererAssetTypeName => CatalogKey;
    internal override IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds =>
        _renderingPath switch
        {
            RenderingPath.Forward => new[]
            {
                AcaciaRenderFeatureIds.Opaque,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Composite,
            },
            RenderingPath.ForwardPlus => new[]
            {
                AcaciaRenderFeatureIds.LightClusters,
                AcaciaRenderFeatureIds.Opaque,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Composite,
            },
            RenderingPath.Deferred => new[]
            {
                AcaciaRenderFeatureIds.GBuffer,
                AcaciaRenderFeatureIds.DeferredLighting,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Composite,
            },
            _ => Array.Empty<AcaciaRenderFeatureId>(),
        };

    internal static byte[] CreateForwardDefaultConfigPayload(bool includeUI = true) =>
        CreateDefaultConfigPayload(RenderingPath.Forward, includeUI);

    internal static byte[] CreateForwardPlusDefaultConfigPayload(bool includeUI = true) =>
        CreateDefaultConfigPayload(RenderingPath.ForwardPlus, includeUI);

    internal static byte[] CreateDeferredDefaultConfigPayload(bool includeUI = true) =>
        CreateDefaultConfigPayload(RenderingPath.Deferred, includeUI);

    protected override void AddRendererSpecificConfig(Dictionary<string, object> config)
    {
        config["rendering_path"] = (int)_renderingPath;
    }

    private static byte[] CreateDefaultConfigPayload(RenderingPath renderingPath, bool includeUI)
    {
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = CatalogKey,
            ["rendering_path"] = (int)renderingPath,
        };
        var features = new List<object>();

        AddDefaultFeature(
            features,
            AcaciaRenderFeatureIdValues.Shadow,
            FeatureSettings(
                ("atlas_size", 2048),
                ("cascade_count", 4),
                ("max_distance", 100.0f),
                ("depth_bias", 0.005f),
                ("slope_bias", 1.5f),
                ("normal_bias", 0.02f),
                ("filter", 1),
                ("cascade_split_lambda", 0.5f),
                ("quality", 1)
            )
        );
        AddDefaultFeature(
            features,
            AcaciaRenderFeatureIdValues.LightClusters,
            FeatureSettings(("tile_size", 16), ("cluster_count_z", 24), ("max_lights_per_cluster", 64))
        );
        if (renderingPath == RenderingPath.Deferred)
        {
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.GBuffer);
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.DeferredLighting);
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Opaque);
        }
        else
        {
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Opaque);
        }
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Sky);
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Transparent);
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Tonemap, FeatureSettings(("contrast", 1.0f)));
        if (includeUI)
        {
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UIWorldSpace);
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UIScreenCamera);
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UIOverlay);
        }
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Composite);
        config["features"] = features;
        return BinaryValueWriter.EncodeTable(config);
    }
}

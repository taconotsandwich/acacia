#nullable enable
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering3D;

/// <summary>Rendering path used by an <see cref="AcaciaRenderer3DAsset"/>.</summary>
public enum RenderingPath
{
    Forward = 0,
    ForwardPlus = 1,
    Deferred = 2,
}

public sealed class AcaciaRenderer3DAsset : AcaciaRendererAsset
{
    [SerializeField]
    [Group("Renderer")]
    [InspectorName("Rendering Path")]
    [InspectorOrder(0)]
    internal RenderingPath rendering_path = RenderingPath.Deferred;

    public RenderingPath RenderingPath
    {
        get => rendering_path;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            rendering_path = value;
        }
    }

    protected override string RendererAssetTypeName => nameof(AcaciaRenderer3DAsset);
    protected override IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds =>
        rendering_path switch
        {
            RenderingPath.Forward => new[]
            {
                AcaciaRenderFeatureIds.OpaqueUnlit,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Composite,
            },
            RenderingPath.ForwardPlus => new[]
            {
                AcaciaRenderFeatureIds.LightClusters,
                AcaciaRenderFeatureIds.OpaqueUnlit,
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

    protected override void ValidateRendererSettings(List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!EnumGuards.IsDefined(rendering_path))
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                RenderPipelineDiagnosticSeverity.Error,
                "ACRP100",
                $"Renderer rendering_path must be Forward, ForwardPlus, or Deferred; got {(int)rendering_path}."));
        }
    }

    protected override void AddRendererSpecificConfig(Dictionary<string, object> config)
    {
        config["rendering_path"] = (int)rendering_path;
    }

    private static byte[] CreateDefaultConfigPayload(
        RenderingPath renderingPath,
        bool includeUI)
    {
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = nameof(AcaciaRenderer3DAsset),
            ["rendering_path"] = (int)renderingPath,
        };
        var features = new List<object>();

        AddDefaultFeature(
            features,
            AcaciaRenderFeatureIdValues.ShadowCsm,
            FeatureSettings(
                ("atlas_size", 2048),
                ("cascade_count", 4),
                ("max_distance", 100.0f),
                ("depth_bias", 0.005f),
                ("slope_bias", 1.5f),
                ("normal_bias", 0.02f),
                ("filter", 1),
                ("cascade_split_lambda", 0.5f),
                ("quality", 1)));
        AddDefaultFeature(
            features,
            AcaciaRenderFeatureIdValues.LightClusters,
            FeatureSettings(
                ("tile_size", 16),
                ("cluster_count_z", 24),
                ("max_lights_per_cluster", 64)));
        if (renderingPath == RenderingPath.Deferred)
        {
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.GBuffer);
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.DeferredLighting);
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.OpaqueUnlit);
        }
        else
        {
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.OpaqueUnlit);
        }
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Sky);
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Transparent);
        AddDefaultFeature(
            features,
            AcaciaRenderFeatureIdValues.Tonemap,
            FeatureSettings(("contrast", 1.0f)));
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

#nullable enable
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering3D;

/// <summary>Rendering path used by an <see cref="AcaciaRendererAsset3D"/>.</summary>
public enum AcaciaRendererPath
{
    Forward = 0,
    ForwardPlus = 1,
    Deferred = 2,
}

public sealed class AcaciaRendererAsset3D : AcaciaRendererAsset
{
    [SerializeField]
    [Group("Renderer")]
    [InspectorName("Rendering Path")]
    [InspectorOrder(0)]
    internal AcaciaRendererPath rendering_path = AcaciaRendererPath.Forward;

    public AcaciaRendererPath RenderingPath
    {
        get => rendering_path;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            rendering_path = value;
        }
    }

    protected override string RendererAssetTypeName => nameof(AcaciaRendererAsset3D);
    protected override string RequirementLabel => rendering_path.ToString();
    protected override IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds =>
        rendering_path switch
        {
            AcaciaRendererPath.Forward => new[]
            {
                AcaciaRenderFeatureIds.OpaqueUnlit,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Composite,
            },
            AcaciaRendererPath.ForwardPlus => new[]
            {
                AcaciaRenderFeatureIds.ForwardPlusLighting,
                AcaciaRenderFeatureIds.OpaqueUnlit,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Composite,
            },
            AcaciaRendererPath.Deferred => new[]
            {
                AcaciaRenderFeatureIds.GBuffer,
                AcaciaRenderFeatureIds.DeferredLighting,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Composite,
            },
            _ => Array.Empty<AcaciaRenderFeatureId>(),
        };

    internal static byte[] CreateForwardDefaultConfigPayload(bool includeUi = true) =>
        CreateDefaultConfigPayload(AcaciaRendererPath.Forward, includeUi);

    internal static byte[] CreateForwardPlusDefaultConfigPayload(bool includeUi = true) =>
        CreateDefaultConfigPayload(AcaciaRendererPath.ForwardPlus, includeUi);

    internal static byte[] CreateDeferredDefaultConfigPayload(bool includeUi = true) =>
        CreateDefaultConfigPayload(AcaciaRendererPath.Deferred, includeUi);

    protected override void ValidateRendererSettings(List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!Enum.IsDefined(typeof(AcaciaRendererPath), rendering_path))
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP100",
                $"Renderer rendering_path must be Forward, ForwardPlus, or Deferred; got {(int)rendering_path}."));
        }
    }

    protected override void ValidateFeatureDomain(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        foreach (var item in features)
        {
            if (item.Feature is not AcaciaRendererFeatureAsset2D)
                continue;

            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP113",
                $"Renderer feature asset '{item.AssetId}' is 2D-only and cannot be used by AcaciaRendererAsset3D."));
        }
    }

    protected override void AddRendererSpecificConfig(Dictionary<string, object> config)
    {
        config["rendering_path"] = (int)rendering_path;
    }

    private static byte[] CreateDefaultConfigPayload(
        AcaciaRendererPath renderingPath,
        bool includeUi)
    {
        var renderer = new AcaciaRendererAsset3D { rendering_path = renderingPath };
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = nameof(AcaciaRendererAsset3D),
            ["rendering_path"] = (int)renderingPath,
            ["render_target"] = renderer.RenderTargetSettings(),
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
                ("filter_radius", 1),
                ("cascade_split_lambda", 0.5f),
                ("quality", 1)));
        if (renderingPath == AcaciaRendererPath.ForwardPlus)
        {
            AddDefaultFeature(
                features,
                AcaciaRenderFeatureIdValues.ForwardPlusLighting,
                FeatureSettings(
                    ("tile_size", 16),
                    ("cluster_count_z", 24),
                    ("max_lights_per_cluster", 64)));
        }
        if (renderingPath == AcaciaRendererPath.Deferred)
        {
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.GBuffer);
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.DeferredLighting);
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.OpaqueUnlit);
        }
        else
        {
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.OpaqueUnlit);
        }
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Skybox);
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Transparent);
        AddDefaultFeature(
            features,
            AcaciaRenderFeatureIdValues.Tonemap,
            FeatureSettings(("exposure", 1.0f), ("contrast", 1.0f)));
        if (includeUi)
        {
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UiWorldSpace);
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UiScreenCamera);
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UiOverlay);
        }
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Composite);
        config["features"] = features;
        return BinaryValueWriter.EncodeTable(config);
    }
}

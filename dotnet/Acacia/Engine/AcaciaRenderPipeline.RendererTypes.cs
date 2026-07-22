#nullable enable
namespace Acacia.Engine;

public sealed class AcaciaRenderer3DAsset : AcaciaRendererAsset
{
    [SerializeField]
    [Group("Renderer")]
    [InspectorName("Rendering Path")]
    [InspectorOrder(0)]
    internal AcaciaRenderer3DPath rendering_path = AcaciaRenderer3DPath.Forward;

    public AcaciaRenderer3DPath RenderingPath
    {
        get => rendering_path;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            rendering_path = value;
        }
    }

    protected override string RendererAssetTypeName => nameof(AcaciaRenderer3DAsset);
    protected override string RequirementLabel => rendering_path.ToString();
    protected override IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds =>
        rendering_path switch
        {
            AcaciaRenderer3DPath.Forward => new[]
            {
                AcaciaRenderFeatureIds.OpaqueUnlit,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Composite,
            },
            AcaciaRenderer3DPath.ForwardPlus => new[]
            {
                AcaciaRenderFeatureIds.ForwardPlusLighting,
                AcaciaRenderFeatureIds.OpaqueUnlit,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Composite,
            },
            AcaciaRenderer3DPath.Deferred => new[]
            {
                AcaciaRenderFeatureIds.GBuffer,
                AcaciaRenderFeatureIds.DeferredLighting,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Composite,
            },
            _ => Array.Empty<AcaciaRenderFeatureId>(),
        };

    internal static byte[] CreateForwardDefaultConfigPayload(bool includeUi = true) =>
        CreateDefaultConfigPayload(AcaciaRenderer3DPath.Forward, includeUi);

    internal static byte[] CreateForwardPlusDefaultConfigPayload(bool includeUi = true) =>
        CreateDefaultConfigPayload(AcaciaRenderer3DPath.ForwardPlus, includeUi);

    internal static byte[] CreateDeferredDefaultConfigPayload(bool includeUi = true) =>
        CreateDefaultConfigPayload(AcaciaRenderer3DPath.Deferred, includeUi);

    protected override void ValidateRendererSettings(List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!Enum.IsDefined(typeof(AcaciaRenderer3DPath), rendering_path))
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
            if (item.Feature is not AcaciaRenderer2DFeatureAsset)
                continue;

            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP113",
                $"Renderer feature asset '{item.AssetId}' is 2D-only and cannot be used by AcaciaRenderer3DAsset."));
        }
    }

    protected override void AddRendererSpecificConfig(Dictionary<string, object> config)
    {
        config["rendering_path"] = (int)rendering_path;
    }

    private static byte[] CreateDefaultConfigPayload(
        AcaciaRenderer3DPath renderingPath,
        bool includeUi)
    {
        var renderer = new AcaciaRenderer3DAsset { rendering_path = renderingPath };
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = nameof(AcaciaRenderer3DAsset),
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
        if (renderingPath == AcaciaRenderer3DPath.ForwardPlus)
        {
            AddDefaultFeature(
                features,
                AcaciaRenderFeatureIdValues.ForwardPlusLighting,
                FeatureSettings(
                    ("tile_size", 16),
                    ("cluster_count_z", 24),
                    ("max_lights_per_cluster", 64)));
        }
        if (renderingPath == AcaciaRenderer3DPath.Deferred)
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

public sealed class AcaciaRenderer2DAsset : AcaciaRendererAsset
{
    protected override string RendererAssetTypeName => nameof(AcaciaRenderer2DAsset);
    protected override string RequirementLabel => "2D";
    protected override bool Is2DRenderer => true;
    protected override IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds => new[]
    {
        AcaciaRenderFeatureIds.Render2D,
        AcaciaRenderFeatureIds.Composite,
    };

    internal static byte[] CreateDefaultConfigPayload(bool includeUi = true)
    {
        var renderer = new AcaciaRenderer2DAsset();
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = nameof(AcaciaRenderer2DAsset),
            ["render_target"] = renderer.RenderTargetSettings(),
        };
        var features = new List<object>();
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Render2D);
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Composite);
        if (includeUi)
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UiOverlay);
        config["features"] = features;
        return BinaryValueWriter.EncodeTable(config);
    }

    protected override void ValidateFeatureDomain(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        foreach (var item in features)
        {
            if (item.Feature is not AcaciaRenderer3DFeatureAsset)
                continue;

            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP113",
                $"Renderer feature asset '{item.AssetId}' is 3D-only and cannot be used by AcaciaRenderer2DAsset."));
        }
    }
}

/// <summary>Base class for authorable renderer feature data assets.</summary>
public abstract class AcaciaRendererFeatureAsset : AcaciaData
{
    [SerializeField]
    [Group("Feature")]
    [InspectorName("Enabled")]
    [InspectorOrder(0)]
    internal bool enabled = true;
    [SerializeField]
    [InspectorName("Order")]
    [InspectorOrder(1)]
    [EndGroup]
    internal int order = 0;

    public bool Enabled
    {
        get => enabled;
        set => enabled = value;
    }

    public int Order
    {
        get => order;
        set => order = value;
    }

    public abstract AcaciaRenderFeatureId FeatureId { get; }
    public virtual string DisplayName => FeatureId.ToString();
    /// <summary>True when this feature can be serialized into the native render pipeline today.</summary>
    public bool IsNativeBacked => AcaciaRendererAsset.IsNativeBackedFeatureId(FeatureId);

    internal virtual IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        Array.Empty<AcaciaRenderFeatureSetting>();

    public virtual void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
    }

    internal static AcaciaRenderFeatureSetting Setting(string key, bool value) =>
        new(key, value);

    internal static AcaciaRenderFeatureSetting Setting(string key, int value) =>
        new(key, value);

    internal static AcaciaRenderFeatureSetting Setting(string key, float value) =>
        new(key, value);

    internal static AcaciaRenderFeatureSetting Setting(string key, string value) =>
        new(key, value);

    protected static void AddInvalidSetting(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics,
        string setting,
        string message)
    {
        diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
            AcaciaRenderPipelineDiagnosticSeverity.Error,
            "ACRP120",
            $"Renderer feature asset '{assetId}' has invalid setting '{setting}': {message}"));
    }

    protected static void AddUnsupportedSetting(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics,
        string setting,
        string message)
    {
        diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
            AcaciaRenderPipelineDiagnosticSeverity.Error,
            "ACRP112",
            $"Renderer feature asset '{assetId}' uses unsupported setting '{setting}': {message}"));
    }

    protected static bool IsFinite(float value) =>
        float.IsFinite(value);
}

public abstract class AcaciaRenderer3DFeatureAsset : AcaciaRendererFeatureAsset
{
}

public abstract class AcaciaRenderer2DFeatureAsset : AcaciaRendererFeatureAsset
{
}

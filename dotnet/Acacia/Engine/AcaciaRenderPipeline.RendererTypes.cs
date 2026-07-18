#nullable enable
using System.Globalization;
using System.Text;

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

    internal static string CreateForwardDefaultConfigToml(bool includeUi = true) =>
        CreateDefaultConfigToml(AcaciaRenderer3DPath.Forward, includeUi);

    internal static string CreateForwardPlusDefaultConfigToml(bool includeUi = true) =>
        CreateDefaultConfigToml(AcaciaRenderer3DPath.ForwardPlus, includeUi);

    internal static string CreateDeferredDefaultConfigToml(bool includeUi = true) =>
        CreateDefaultConfigToml(AcaciaRenderer3DPath.Deferred, includeUi);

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

    protected override void AppendRendererSpecificConfig(StringBuilder sb)
    {
        sb.Append("rendering_path = ");
        sb.AppendLine(((int)rendering_path).ToString(CultureInfo.InvariantCulture));
    }

    private static string CreateDefaultConfigToml(AcaciaRenderer3DPath renderingPath, bool includeUi)
    {
        var renderer = new AcaciaRenderer3DAsset { rendering_path = renderingPath };
        var sb = new StringBuilder();
        sb.AppendLine("type = \"AcaciaRenderer3DAsset\"");
        renderer.AppendRendererSpecificConfig(sb);
        renderer.AppendRenderTargetSettings(sb);

        AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.ShadowCsm, "atlas_size = 2048, cascade_count = 4, max_distance = 100.0, depth_bias = 0.005, slope_bias = 1.5, normal_bias = 0.02, filter_radius = 1, cascade_split_lambda = 0.5, quality = 1");
        if (renderingPath == AcaciaRenderer3DPath.ForwardPlus)
            AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.ForwardPlusLighting, "tile_size = 16, cluster_count_z = 24, max_lights_per_cluster = 64");
        if (renderingPath == AcaciaRenderer3DPath.Deferred)
        {
            AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.GBuffer);
            AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.DeferredLighting);
            AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.OpaqueUnlit);
        }
        else
        {
            AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.OpaqueUnlit);
        }
        AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.Skybox);
        AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.Transparent);
        AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.Tonemap, "exposure = 1.0, contrast = 1.0");
        if (includeUi)
        {
            AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.UiWorldSpace);
            AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.UiScreenCamera);
            AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.UiOverlay);
        }
        AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.Composite);
        return sb.ToString();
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

    internal static string CreateDefaultConfigToml(bool includeUi = true)
    {
        var renderer = new AcaciaRenderer2DAsset();
        var sb = new StringBuilder();
        sb.AppendLine("type = \"AcaciaRenderer2DAsset\"");
        renderer.AppendRenderTargetSettings(sb);
        AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.Render2D);
        AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.Composite);
        if (includeUi)
            AppendDefaultFeature(sb, AcaciaRenderFeatureIdValues.UiOverlay);
        return sb.ToString();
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
        new(key, value ? "true" : "false");

    internal static AcaciaRenderFeatureSetting Setting(string key, int value) =>
        new(key, value.ToString(CultureInfo.InvariantCulture));

    internal static AcaciaRenderFeatureSetting Setting(string key, float value) =>
        new(key, value.ToString("G7", CultureInfo.InvariantCulture));

    internal static AcaciaRenderFeatureSetting Setting(string key, string value) =>
        new(key, $"\"{EscapeTomlString(value)}\"");

    protected static string EscapeTomlString(string value) =>
        value.Replace("\\", "\\\\", StringComparison.Ordinal)
            .Replace("\"", "\\\"", StringComparison.Ordinal);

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

#nullable enable
using System.Globalization;
using System.Text;

namespace Acacia.Engine;

/// <summary>Rendering path used by an <see cref="AcaciaRenderer3DAsset"/>.</summary>
public enum AcaciaRenderer3DPath
{
    Forward = 0,
    ForwardPlus = 1,
    Deferred = 2,
}

public enum AcaciaRenderSourceKind
{
    Camera3D = 0,
    Camera2D = 1,
}

public enum AcaciaMsaaSampleCount
{
    One = 1,
    Two = 2,
    Four = 4,
    Eight = 8,
}

public enum AcaciaHdrRenderTargetFormat
{
    Rgba16Float,
    Rgba32Float,
    Rg11B10Ufloat,
}

public enum AcaciaLdrRenderTargetFormat
{
    Rgba8UnormSrgb,
    Bgra8UnormSrgb,
    Rgba8Unorm,
    Bgra8Unorm,
}

public enum AcaciaDepthRenderTargetFormat
{
    Depth32Float,
    Depth24Plus,
    Depth24PlusStencil8,
}

public enum AcaciaShadowQuality
{
    Low,
    Medium,
    High,
    Ultra,
}

public enum AcaciaAntiAliasingMode
{
    None,
    Fxaa,
}

public enum AcaciaColorGradingMode
{
    Off,
    Simple,
}

/// <summary>Typed render feature ID used by renderer features and runtime feature toggles.</summary>
public readonly struct AcaciaRenderFeatureId : IEquatable<AcaciaRenderFeatureId>
{
    public AcaciaRenderFeatureId(string value)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(value);
        Value = value;
    }

    public string Value { get; }
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public bool Equals(AcaciaRenderFeatureId other) =>
        string.Equals(Value, other.Value, StringComparison.Ordinal);

    public override bool Equals(object? obj) =>
        obj is AcaciaRenderFeatureId other && Equals(other);

    public override int GetHashCode() =>
        StringComparer.Ordinal.GetHashCode(Value ?? "");

    public override string ToString() => Value ?? "";

    public static bool operator ==(AcaciaRenderFeatureId left, AcaciaRenderFeatureId right) =>
        left.Equals(right);

    public static bool operator !=(AcaciaRenderFeatureId left, AcaciaRenderFeatureId right) =>
        !left.Equals(right);
}

internal static class AcaciaRenderFeatureIdValues
{
    internal const string ShadowCsm = "acacia::shadow_csm";
    internal const string OpaqueUnlit = "acacia::opaque_unlit";
    internal const string Transparent = "acacia::transparent";
    internal const string ForwardPlusLighting = "acacia::forward_plus_lighting";
    internal const string GBuffer = "acacia::gbuffer";
    internal const string DepthCopy = "acacia::depth_copy";
    internal const string Decals = "acacia::decals";
    internal const string Ssao = "acacia::ssao";
    internal const string DeferredLighting = "acacia::deferred_lighting";
    internal const string Skybox = "acacia::skybox";
    internal const string HizBuild = "acacia::hiz_build";
    internal const string Ssr = "acacia::ssr";
    internal const string Volumetric = "acacia::volumetric";
    internal const string Bloom = "acacia::bloom";
    internal const string ColorGrading = "acacia::color_grading";
    internal const string AntiAliasing = "acacia::anti_aliasing";
    internal const string Tonemap = "acacia::tonemap";
    internal const string Render2D = "acacia::render2d";
    internal const string UiOverlay = "acacia::ui_overlay";
    internal const string UiScreenCamera = "acacia::ui_screen_camera";
    internal const string UiWorldSpace = "acacia::ui_world_space";
    internal const string Composite = "acacia::composite";
    internal const string GpuCull = "acacia::gpu_cull";
    internal const string IndirectDraw = "acacia::indirect_draw";
    internal const string SkinnedMeshes = "acacia::skinned_meshes";
}

/// <summary>Stable IDs for Acacia's built-in render pipeline features.</summary>
public static class AcaciaRenderFeatureIds
{
    public static AcaciaRenderFeatureId ShadowCsm { get; } = new(AcaciaRenderFeatureIdValues.ShadowCsm);
    public static AcaciaRenderFeatureId OpaqueUnlit { get; } = new(AcaciaRenderFeatureIdValues.OpaqueUnlit);
    public static AcaciaRenderFeatureId Transparent { get; } = new(AcaciaRenderFeatureIdValues.Transparent);
    public static AcaciaRenderFeatureId ForwardPlusLighting { get; } = new(AcaciaRenderFeatureIdValues.ForwardPlusLighting);
    public static AcaciaRenderFeatureId GBuffer { get; } = new(AcaciaRenderFeatureIdValues.GBuffer);
    public static AcaciaRenderFeatureId DepthCopy { get; } = new(AcaciaRenderFeatureIdValues.DepthCopy);
    public static AcaciaRenderFeatureId Decals { get; } = new(AcaciaRenderFeatureIdValues.Decals);
    public static AcaciaRenderFeatureId Ssao { get; } = new(AcaciaRenderFeatureIdValues.Ssao);
    public static AcaciaRenderFeatureId DeferredLighting { get; } = new(AcaciaRenderFeatureIdValues.DeferredLighting);
    public static AcaciaRenderFeatureId Skybox { get; } = new(AcaciaRenderFeatureIdValues.Skybox);
    internal static AcaciaRenderFeatureId HizBuild { get; } = new(AcaciaRenderFeatureIdValues.HizBuild);
    internal static AcaciaRenderFeatureId Ssr { get; } = new(AcaciaRenderFeatureIdValues.Ssr);
    internal static AcaciaRenderFeatureId Volumetric { get; } = new(AcaciaRenderFeatureIdValues.Volumetric);
    public static AcaciaRenderFeatureId Bloom { get; } = new(AcaciaRenderFeatureIdValues.Bloom);
    public static AcaciaRenderFeatureId ColorGrading { get; } = new(AcaciaRenderFeatureIdValues.ColorGrading);
    public static AcaciaRenderFeatureId AntiAliasing { get; } = new(AcaciaRenderFeatureIdValues.AntiAliasing);
    public static AcaciaRenderFeatureId Tonemap { get; } = new(AcaciaRenderFeatureIdValues.Tonemap);
    public static AcaciaRenderFeatureId Render2D { get; } = new(AcaciaRenderFeatureIdValues.Render2D);
    public static AcaciaRenderFeatureId UiOverlay { get; } = new(AcaciaRenderFeatureIdValues.UiOverlay);
    public static AcaciaRenderFeatureId UiScreenCamera { get; } = new(AcaciaRenderFeatureIdValues.UiScreenCamera);
    public static AcaciaRenderFeatureId UiWorldSpace { get; } = new(AcaciaRenderFeatureIdValues.UiWorldSpace);
    public static AcaciaRenderFeatureId Composite { get; } = new(AcaciaRenderFeatureIdValues.Composite);
    internal static AcaciaRenderFeatureId GpuCull { get; } = new(AcaciaRenderFeatureIdValues.GpuCull);
    public static AcaciaRenderFeatureId IndirectDraw { get; } = new(AcaciaRenderFeatureIdValues.IndirectDraw);
    internal static AcaciaRenderFeatureId SkinnedMeshes { get; } = new(AcaciaRenderFeatureIdValues.SkinnedMeshes);
}

/// <summary>A native renderer feature setting key/value pair.</summary>
internal readonly record struct AcaciaRenderFeatureSetting(string Key, string TomlValue);

/// <summary>Resolved renderer feature data ready to serialize into the native pipeline config.</summary>
internal sealed record AcaciaRenderFeatureDescriptor(
    AcaciaRenderFeatureId Id,
    bool Enabled,
    IReadOnlyList<AcaciaRenderFeatureSetting> Settings);

public enum AcaciaRenderPipelineDiagnosticSeverity
{
    Error,
    Warning,
}

public sealed record AcaciaRenderPipelineDiagnostic(
    AcaciaRenderPipelineDiagnosticSeverity Severity,
    string Code,
    string Message);

/// <summary>Read-only metadata for a feature currently registered in the native render pipeline.</summary>
public readonly record struct AcaciaRenderPipelineFeatureInfo(
    int Index,
    AcaciaRenderFeatureId Id,
    string Name,
    bool Enabled);

/// <summary>Project-level Acacia render pipeline asset.</summary>
[ProjectSettings("render_pipeline")]
public class AcaciaRenderPipelineAsset : AcaciaData
{
    [SerializeField]
    [InspectorName("Default Camera3D Renderer")]
    [InspectorOrder(0)]
    [Tooltip("Renderer asset used by Camera3D sources at project startup.")]
    internal string default_camera3d_renderer = "";

    [SerializeField]
    [InspectorName("Default Camera2D Renderer")]
    [InspectorOrder(1)]
    [Tooltip("Renderer asset used by Camera2D sources when the 2D compositor is active.")]
    internal string default_camera2d_renderer = "";

    public AssetRef<AcaciaRenderer3DAsset> DefaultCamera3DRenderer
    {
        get => string.IsNullOrWhiteSpace(default_camera3d_renderer)
            ? AssetRef<AcaciaRenderer3DAsset>.Empty
            : AssetRef<AcaciaRenderer3DAsset>.Parse(default_camera3d_renderer);
        set => default_camera3d_renderer = value.IsEmpty ? "" : value.Id.ToString();
    }

    public AssetRef<AcaciaRenderer2DAsset> DefaultCamera2DRenderer
    {
        get => string.IsNullOrWhiteSpace(default_camera2d_renderer)
            ? AssetRef<AcaciaRenderer2DAsset>.Empty
            : AssetRef<AcaciaRenderer2DAsset>.Parse(default_camera2d_renderer);
        set => default_camera2d_renderer = value.IsEmpty ? "" : value.Id.ToString();
    }

    public AssetRef<AcaciaRendererAsset> DefaultRendererFor(AcaciaRenderSourceKind sourceKind)
    {
        return sourceKind switch
        {
            AcaciaRenderSourceKind.Camera3D => string.IsNullOrWhiteSpace(default_camera3d_renderer)
                ? AssetRef<AcaciaRendererAsset>.Empty
                : AssetRef<AcaciaRendererAsset>.Parse(default_camera3d_renderer),
            AcaciaRenderSourceKind.Camera2D => string.IsNullOrWhiteSpace(default_camera2d_renderer)
                ? AssetRef<AcaciaRendererAsset>.Empty
                : AssetRef<AcaciaRendererAsset>.Parse(default_camera2d_renderer),
            _ => throw new ArgumentOutOfRangeException(nameof(sourceKind), sourceKind, null),
        };
    }

    public IReadOnlyList<AcaciaRenderPipelineDiagnostic> Validate()
    {
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        var rendererRefs = new[]
        {
            (
                Label: "Camera3D",
                Value: default_camera3d_renderer,
                IsEmpty: DefaultCamera3DRenderer.IsEmpty),
            (
                Label: "Camera2D",
                Value: default_camera2d_renderer,
                IsEmpty: DefaultCamera2DRenderer.IsEmpty),
        };

        if (rendererRefs.All(renderer => renderer.IsEmpty))
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP001",
                "Render pipeline asset must assign at least one default camera renderer asset."));
            return diagnostics;
        }

        ValidateDefaultRenderer(DefaultCamera3DRenderer, "Camera3D", default_camera3d_renderer, diagnostics);
        ValidateDefaultRenderer(DefaultCamera2DRenderer, "Camera2D", default_camera2d_renderer, diagnostics);

        return diagnostics;
    }

    private static void ValidateDefaultRenderer<T>(
        AssetRef<T> rendererRef,
        string label,
        string serializedValue,
        List<AcaciaRenderPipelineDiagnostic> diagnostics) where T : AcaciaRendererAsset
    {
        if (rendererRef.IsEmpty)
            return;

        using var handle = Assets.Load(rendererRef);
        if (!handle.IsLoaded)
        {
            var error = handle.Error ?? "Unknown asset load failure.";
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP002",
                $"Default {label} renderer asset '{serializedValue}' failed to load: {error}"));
            return;
        }

        diagnostics.AddRange(handle.Asset.Validate());
    }
}

/// <summary>Renderer asset containing native-backed target settings and the ordered render-feature list.</summary>
public abstract class AcaciaRendererAsset : AcaciaData
{
    private enum PipelineSlotKind
    {
        Color,
        Depth,
        Buffer,
    }

    private readonly record struct PipelineSlot(PipelineSlotKind Kind, string Name);

    [SerializeField]
    [Group("Target")]
    [InspectorName("Render Scale")]
    [InspectorOrder(10)]
    [Range(0.1f, 4.0f)]
    internal float render_scale = 1.0f;
    [SerializeField]
    [InspectorName("HDR Format")]
    [InspectorOrder(11)]
    internal AcaciaHdrRenderTargetFormat hdr_format = AcaciaHdrRenderTargetFormat.Rgba16Float;
    [SerializeField]
    [InspectorName("LDR Format")]
    [InspectorOrder(12)]
    internal AcaciaLdrRenderTargetFormat ldr_format = AcaciaLdrRenderTargetFormat.Rgba8UnormSrgb;
    [SerializeField]
    [InspectorName("Depth Format")]
    [InspectorOrder(13)]
    internal AcaciaDepthRenderTargetFormat depth_format = AcaciaDepthRenderTargetFormat.Depth32Float;
    [SerializeField]
    [InspectorName("MSAA Samples")]
    [InspectorOrder(14)]
    internal int sample_count = 1;

    /// <summary>Ordered asset ID list of <see cref="AcaciaRendererFeatureAsset"/> entries.</summary>
    [SerializeField]
    [Group("Features")]
    [InspectorName("Feature Assets")]
    [InspectorOrder(20)]
    [EndGroup]
    internal string[] feature_assets = Array.Empty<string>();

    protected abstract string RendererAssetTypeName { get; }
    protected abstract string RequirementLabel { get; }
    protected abstract IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds { get; }
    protected virtual bool Is2DRenderer => false;

    public float RenderScale
    {
        get => render_scale;
        set => render_scale = value;
    }

    public AcaciaHdrRenderTargetFormat HdrFormat
    {
        get => hdr_format;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            hdr_format = value;
        }
    }

    public AcaciaLdrRenderTargetFormat LdrFormat
    {
        get => ldr_format;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ldr_format = value;
        }
    }

    public AcaciaDepthRenderTargetFormat DepthFormat
    {
        get => depth_format;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            depth_format = value;
        }
    }

    public int SampleCount
    {
        get => sample_count;
        set
        {
            if (value is not (1 or 2 or 4 or 8))
                throw new ArgumentOutOfRangeException(nameof(value), value, "SampleCount must be 1, 2, 4, or 8.");
            sample_count = value;
        }
    }

    public AcaciaMsaaSampleCount MsaaSampleCount
    {
        get => (AcaciaMsaaSampleCount)sample_count;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            sample_count = (int)value;
        }
    }

    public IReadOnlyList<AssetRef<AcaciaRendererFeatureAsset>> FeatureAssets
    {
        get
        {
            var featureAssetIds = feature_assets ?? Array.Empty<string>();
            var result = new List<AssetRef<AcaciaRendererFeatureAsset>>(featureAssetIds.Length);
            foreach (var assetId in featureAssetIds)
            {
                if (AssetRef<AcaciaRendererFeatureAsset>.TryParse(assetId, out var asset))
                    result.Add(asset);
                else
                    result.Add(AssetRef<AcaciaRendererFeatureAsset>.Empty);
            }
            return result;
        }
    }

    public void SetFeatureAssets(params AssetRef<AcaciaRendererFeatureAsset>[] features)
    {
        ArgumentNullException.ThrowIfNull(features);
        feature_assets = features
            .Select(feature => feature.IsEmpty ? "" : feature.Id.ToString())
            .ToArray();
    }

    public void ClearFeatureAssets() =>
        feature_assets = Array.Empty<string>();

    internal IReadOnlyList<AcaciaRenderFeatureDescriptor> GetFeatureDescriptors() =>
        LoadFeatureAssetDescriptors();

    public IReadOnlyList<AcaciaRenderPipelineDiagnostic> Validate()
    {
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        if (!float.IsFinite(render_scale) || render_scale <= 0.0f)
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP100",
                "Renderer render_scale must be finite and greater than zero."));
        }
        if (sample_count is not (1 or 2 or 4 or 8))
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP100",
                "Renderer sample_count must be 1, 2, 4, or 8."));
        }

        var loadedFeatures = LoadFeatureAssetsForValidation(diagnostics);
        ValidateRendererSettings(diagnostics);
        ValidateFeatureSettings(loadedFeatures, diagnostics);
        ValidateFeatureIds(loadedFeatures, diagnostics);
        ValidateFeatureDomain(loadedFeatures, diagnostics);
        ValidateRequiredFeatures(loadedFeatures, diagnostics);
        ValidatePathFeatureOrder(loadedFeatures, diagnostics);
        ValidateFeatureDependencies(loadedFeatures, diagnostics);
        return diagnostics;
    }

    /// <summary>
    /// Validate the asset for the additive startup merge, where it is layered onto
    /// the plugin-assembled baseline rather than defining the whole pipeline.
    /// </summary>
    /// <remarks>
    /// Only the checks that hold for a partial, additive asset run here: render
    /// target sanity, the path being a known one, and each authored feature being
    /// self-valid (settings + supported id). The self-completeness checks that
    /// <see cref="Validate"/> applies for a full-replace asset are intentionally
    /// skipped -- in additive mode the baseline supplies the path-required passes
    /// (e.g. gbuffer, deferred_lighting) and owns the overall feature ordering, so
    /// requiring the authored asset to repeat them would reject every legitimate
    /// "layer one post-process on top" asset. The native merge re-validates the
    /// resulting pipeline (slots, ordering) and the rendering_path against the real
    /// baseline, so those invariants are still enforced -- on the merged whole.
    /// </remarks>
    public IReadOnlyList<AcaciaRenderPipelineDiagnostic> ValidateForAdditiveMerge()
    {
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        if (!float.IsFinite(render_scale) || render_scale <= 0.0f)
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP100",
                "Renderer render_scale must be finite and greater than zero."));
        }
        if (sample_count is not (1 or 2 or 4 or 8))
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP100",
                "Renderer sample_count must be 1, 2, 4, or 8."));
        }

        var loadedFeatures = LoadFeatureAssetsForValidation(diagnostics);
        ValidateRendererSettings(diagnostics);
        ValidateFeatureSettings(loadedFeatures, diagnostics);
        ValidateFeatureIds(loadedFeatures, diagnostics);
        ValidateFeatureDomain(loadedFeatures, diagnostics);
        return diagnostics;
    }

    private IReadOnlyList<AcaciaRenderFeatureDescriptor> LoadFeatureAssetDescriptors()
    {
        var featureAssetIds = feature_assets ?? Array.Empty<string>();
        var featuresByOrder = new List<(int Index, AcaciaRendererFeatureAsset Feature)>();
        for (int i = 0; i < featureAssetIds.Length; i++)
        {
            var assetId = featureAssetIds[i];
            if (string.IsNullOrWhiteSpace(assetId))
                continue;

            if (!AssetRef<AcaciaRendererFeatureAsset>.TryParse(assetId, out var featureRef))
                throw new InvalidOperationException(
                    $"Renderer feature asset '{assetId}' is not a valid asset reference.");

            using var handle = Assets.Load(featureRef);
            if (!handle.IsLoaded)
            {
                var error = handle.Error ?? "Unknown asset load failure.";
                throw new InvalidOperationException(
                    $"Renderer feature asset '{assetId}' failed to load: {error}");
            }

            featuresByOrder.Add((i, handle.Asset));
        }

        var result = new List<AcaciaRenderFeatureDescriptor>(featuresByOrder.Count);
        foreach (var item in featuresByOrder.OrderBy(item => item.Feature.order).ThenBy(item => item.Index))
        {
            var feature = item.Feature;
            result.Add(new AcaciaRenderFeatureDescriptor(
                feature.FeatureId,
                feature.enabled,
                feature.GetSettings()));
        }
        return result;
    }

    private List<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> LoadFeatureAssetsForValidation(
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        var featureAssetIds = feature_assets ?? Array.Empty<string>();
        var loaded = new List<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)>();
        var seenAssetIds = new HashSet<string>(StringComparer.Ordinal);
        for (int i = 0; i < featureAssetIds.Length; i++)
        {
            var assetId = featureAssetIds[i];
            if (string.IsNullOrWhiteSpace(assetId))
            {
                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP101",
                    $"Renderer feature_assets[{i}] is empty."));
                continue;
            }

            if (!seenAssetIds.Add(assetId))
            {
                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP102",
                    $"Renderer feature asset '{assetId}' is listed more than once."));
            }

            if (!AssetRef<AcaciaRendererFeatureAsset>.TryParse(assetId, out var featureRef))
            {
                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP103",
                    $"Renderer feature asset '{assetId}' is not a valid asset reference."));
                continue;
            }

            using var handle = Assets.Load(featureRef);
            if (!handle.IsLoaded)
            {
                var error = handle.Error ?? "Unknown asset load failure.";
                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP103",
                    $"Renderer feature asset '{assetId}' failed to load: {error}"));
                continue;
            }

            if (handle.Asset.order < 0)
            {
                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP104",
                    $"Renderer feature asset '{assetId}' has a negative order value."));
            }

            loaded.Add((i, assetId, handle.Asset));
        }

        return loaded
            .OrderBy(item => item.Feature.order)
            .ThenBy(item => item.Index)
            .ToList();
    }

    protected virtual void ValidateRendererSettings(List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
    }

    protected virtual void ValidateFeatureDomain(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
    }

    private static void ValidateFeatureSettings(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        foreach (var item in features)
            item.Feature.ValidateSettings(item.AssetId, diagnostics);
    }

    private static void ValidateFeatureIds(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        var seenFeatureIds = new HashSet<AcaciaRenderFeatureId>();
        foreach (var item in features)
        {
            var featureId = item.Feature.FeatureId;
            if (featureId.IsEmpty)
            {
                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP105",
                    $"Renderer feature asset '{item.AssetId}' has an empty feature ID."));
                continue;
            }

            if (!IsKnownFeatureId(featureId))
            {
                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP106",
                    $"Renderer feature asset '{item.AssetId}' uses unknown feature ID '{featureId}'."));
            }
            else if (item.Feature.enabled && !IsNativeBackedFeatureId(featureId))
            {
                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP112",
                    $"Renderer feature asset '{item.AssetId}' uses unsupported feature '{featureId}'."));
            }

            if (!seenFeatureIds.Add(featureId))
            {
                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP107",
                    $"Renderer feature ID '{featureId}' is listed more than once."));
            }
        }
    }

    private void ValidateRequiredFeatures(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        var enabledFeatureIds = new HashSet<AcaciaRenderFeatureId>(
            features
                .Where(item => item.Feature.enabled)
                .Select(item => item.Feature.FeatureId));

        foreach (var requiredFeatureId in RequiredFeatureIds)
        {
            if (enabledFeatureIds.Contains(requiredFeatureId))
                continue;

            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP108",
                $"Renderer '{RequirementLabel}' requires enabled feature '{requiredFeatureId}'."));
        }
    }

    private void ValidatePathFeatureOrder(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        var enabled = features
            .Where(item => item.Feature.enabled)
            .ToList();

        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.ShadowCsm, AcaciaRenderFeatureIds.OpaqueUnlit, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.ForwardPlusLighting, AcaciaRenderFeatureIds.OpaqueUnlit, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.ShadowCsm, AcaciaRenderFeatureIds.GBuffer, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.GBuffer, AcaciaRenderFeatureIds.DeferredLighting, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.DeferredLighting, AcaciaRenderFeatureIds.Skybox, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.DeferredLighting, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.OpaqueUnlit, AcaciaRenderFeatureIds.Skybox, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.OpaqueUnlit, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Skybox, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        if (!Is2DRenderer)
            RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Tonemap, AcaciaRenderFeatureIds.Render2D, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Render2D, AcaciaRenderFeatureIds.UiWorldSpace, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Render2D, AcaciaRenderFeatureIds.UiScreenCamera, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Render2D, AcaciaRenderFeatureIds.UiOverlay, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Render2D, AcaciaRenderFeatureIds.Composite, diagnostics);
        if (!Is2DRenderer)
        {
            RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Tonemap, AcaciaRenderFeatureIds.UiWorldSpace, diagnostics);
            RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Tonemap, AcaciaRenderFeatureIds.UiScreenCamera, diagnostics);
            RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Tonemap, AcaciaRenderFeatureIds.UiOverlay, diagnostics);
        }
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.UiWorldSpace, AcaciaRenderFeatureIds.Composite, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.UiScreenCamera, AcaciaRenderFeatureIds.Composite, diagnostics);
        if (Is2DRenderer)
            RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Composite, AcaciaRenderFeatureIds.UiOverlay, diagnostics);
        else
            RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.UiOverlay, AcaciaRenderFeatureIds.Composite, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Tonemap, AcaciaRenderFeatureIds.Composite, diagnostics);
    }

    private static void RequireFeatureBefore(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> enabled,
        AcaciaRenderFeatureId before,
        AcaciaRenderFeatureId after,
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        var beforeIndex = FindFeatureIndex(enabled, before);
        var afterIndex = FindFeatureIndex(enabled, after);
        if (beforeIndex < 0 || afterIndex < 0 || beforeIndex < afterIndex)
            return;

        diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
            AcaciaRenderPipelineDiagnosticSeverity.Error,
            "ACRP109",
            $"Feature '{before}' must be ordered before '{after}' in the Acacia render pipeline."));
    }

    private static int FindFeatureIndex(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        AcaciaRenderFeatureId featureId)
    {
        for (int i = 0; i < features.Count; i++)
        {
            if (features[i].Feature.FeatureId == featureId)
                return i;
        }
        return -1;
    }

    private void ValidateFeatureDependencies(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        var availableSlots = new HashSet<PipelineSlot>
        {
            new(PipelineSlotKind.Buffer, "light_buffer"),
        };

        foreach (var item in features)
        {
            var feature = item.Feature;
            if (!feature.enabled)
                continue;

            foreach (var requiredSlot in GetRequiredSlots(feature.FeatureId))
            {
                if (availableSlots.Contains(requiredSlot))
                    continue;

                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP109",
                    $"Feature '{feature.FeatureId}' requires missing slot '{FormatSlot(requiredSlot)}'."));
            }

            foreach (var producedSlot in GetProducedSlots(feature.FeatureId))
                availableSlots.Add(producedSlot);
        }
    }

    internal static bool IsKnownFeatureId(AcaciaRenderFeatureId featureId) =>
        featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.ShadowCsm => true,
            AcaciaRenderFeatureIdValues.ForwardPlusLighting => true,
            AcaciaRenderFeatureIdValues.OpaqueUnlit => true,
            AcaciaRenderFeatureIdValues.Transparent => true,
            AcaciaRenderFeatureIdValues.GBuffer => true,
            AcaciaRenderFeatureIdValues.DepthCopy => true,
            AcaciaRenderFeatureIdValues.Decals => true,
            AcaciaRenderFeatureIdValues.Ssao => true,
            AcaciaRenderFeatureIdValues.DeferredLighting => true,
            AcaciaRenderFeatureIdValues.Skybox => true,
            AcaciaRenderFeatureIdValues.HizBuild => true,
            AcaciaRenderFeatureIdValues.Ssr => true,
            AcaciaRenderFeatureIdValues.Volumetric => true,
            AcaciaRenderFeatureIdValues.Bloom => true,
            AcaciaRenderFeatureIdValues.ColorGrading => true,
            AcaciaRenderFeatureIdValues.AntiAliasing => true,
            AcaciaRenderFeatureIdValues.Tonemap => true,
            AcaciaRenderFeatureIdValues.Render2D => true,
            AcaciaRenderFeatureIdValues.UiOverlay => true,
            AcaciaRenderFeatureIdValues.UiScreenCamera => true,
            AcaciaRenderFeatureIdValues.UiWorldSpace => true,
            AcaciaRenderFeatureIdValues.Composite => true,
            AcaciaRenderFeatureIdValues.GpuCull => true,
            AcaciaRenderFeatureIdValues.IndirectDraw => true,
            AcaciaRenderFeatureIdValues.SkinnedMeshes => true,
            _ => false,
        };

    internal static bool IsNativeBackedFeatureId(AcaciaRenderFeatureId featureId) =>
        featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.ShadowCsm => true,
            AcaciaRenderFeatureIdValues.ForwardPlusLighting => true,
            AcaciaRenderFeatureIdValues.OpaqueUnlit => true,
            AcaciaRenderFeatureIdValues.Transparent => true,
            AcaciaRenderFeatureIdValues.GBuffer => true,
            AcaciaRenderFeatureIdValues.DepthCopy => true,
            AcaciaRenderFeatureIdValues.Decals => true,
            AcaciaRenderFeatureIdValues.Ssao => true,
            AcaciaRenderFeatureIdValues.DeferredLighting => true,
            AcaciaRenderFeatureIdValues.Skybox => true,
            AcaciaRenderFeatureIdValues.Bloom => true,
            AcaciaRenderFeatureIdValues.ColorGrading => true,
            AcaciaRenderFeatureIdValues.AntiAliasing => true,
            AcaciaRenderFeatureIdValues.Tonemap => true,
            AcaciaRenderFeatureIdValues.Render2D => true,
            AcaciaRenderFeatureIdValues.UiOverlay => true,
            AcaciaRenderFeatureIdValues.UiScreenCamera => true,
            AcaciaRenderFeatureIdValues.UiWorldSpace => true,
            AcaciaRenderFeatureIdValues.Composite => true,
            AcaciaRenderFeatureIdValues.IndirectDraw => true,
            _ => false,
        };

    private IReadOnlyList<PipelineSlot> GetRequiredSlots(AcaciaRenderFeatureId featureId)
    {
        if (Is2DRenderer && featureId.Value == AcaciaRenderFeatureIdValues.UiOverlay)
        {
            return new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "swapchain"),
            };
        }

        return featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.DepthCopy => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "emissive"),
            },
            AcaciaRenderFeatureIdValues.ForwardPlusLighting => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "light_buffer"),
            },
            AcaciaRenderFeatureIdValues.Transparent => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Decals => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
            },
            AcaciaRenderFeatureIdValues.Ssao => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
            },
            AcaciaRenderFeatureIdValues.DeferredLighting => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
                new PipelineSlot(PipelineSlotKind.Color, "metallic_roughness"),
                new PipelineSlot(PipelineSlotKind.Color, "emissive"),
                new PipelineSlot(PipelineSlotKind.Buffer, "light_buffer"),
            },
            AcaciaRenderFeatureIdValues.Skybox => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.HizBuild => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
            },
            AcaciaRenderFeatureIdValues.Ssr => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
                new PipelineSlot(PipelineSlotKind.Color, "metallic_roughness"),
            },
            AcaciaRenderFeatureIdValues.Volumetric => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "light_buffer"),
            },
            AcaciaRenderFeatureIdValues.Bloom => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.ColorGrading => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.Tonemap => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.AntiAliasing => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.UiOverlay => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.UiScreenCamera => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.UiWorldSpace => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Composite => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            _ => Array.Empty<PipelineSlot>(),
        };
    }

    private IReadOnlyList<PipelineSlot> GetProducedSlots(AcaciaRenderFeatureId featureId)
    {
        if (Is2DRenderer && featureId.Value == AcaciaRenderFeatureIdValues.UiOverlay)
        {
            return new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "swapchain"),
            };
        }

        return featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.ShadowCsm => new[]
            {
                new PipelineSlot(PipelineSlotKind.Depth, "shadow_atlas"),
            },
            AcaciaRenderFeatureIdValues.OpaqueUnlit => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Transparent => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.ForwardPlusLighting => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "forward_plus_params"),
                new PipelineSlot(PipelineSlotKind.Buffer, "forward_plus_clusters"),
                new PipelineSlot(PipelineSlotKind.Buffer, "forward_plus_light_indices"),
            },
            AcaciaRenderFeatureIdValues.GBuffer => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
                new PipelineSlot(PipelineSlotKind.Color, "metallic_roughness"),
                new PipelineSlot(PipelineSlotKind.Color, "emissive"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.DepthCopy => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
            },
            AcaciaRenderFeatureIdValues.Decals => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
            },
            AcaciaRenderFeatureIdValues.Ssao => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ao_blurred"),
            },
            AcaciaRenderFeatureIdValues.DeferredLighting => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.Skybox => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.HizBuild => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "hiz_pyramid"),
            },
            AcaciaRenderFeatureIdValues.Ssr => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ssr_result"),
            },
            AcaciaRenderFeatureIdValues.Volumetric => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "volumetric_result"),
            },
            AcaciaRenderFeatureIdValues.Bloom => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "bloomed_hdr"),
                new PipelineSlot(PipelineSlotKind.Color, "bloom_result"),
            },
            AcaciaRenderFeatureIdValues.ColorGrading => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "color_graded_hdr"),
            },
            AcaciaRenderFeatureIdValues.Tonemap => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.Render2D => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
                new PipelineSlot(PipelineSlotKind.Color, "sprite_normal"),
            },
            AcaciaRenderFeatureIdValues.AntiAliasing => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "anti_aliased_ldr"),
            },
            AcaciaRenderFeatureIdValues.UiOverlay => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.UiScreenCamera => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.UiWorldSpace => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.Composite => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "swapchain"),
            },
            AcaciaRenderFeatureIdValues.GpuCull => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "instance_data"),
                new PipelineSlot(PipelineSlotKind.Buffer, "indirect_args"),
                new PipelineSlot(PipelineSlotKind.Buffer, "visible_instances"),
            },
            AcaciaRenderFeatureIdValues.IndirectDraw => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "indirect_draw_args"),
            },
            _ => Array.Empty<PipelineSlot>(),
        };
    }

    private static string FormatSlot(PipelineSlot slot) =>
        slot.Kind switch
        {
            PipelineSlotKind.Color => $"color:{slot.Name}",
            PipelineSlotKind.Depth => $"depth:{slot.Name}",
            PipelineSlotKind.Buffer => $"buffer:{slot.Name}",
            _ => slot.Name,
        };

    internal string ToPipelineConfigToml()
    {
        var sb = new StringBuilder();
        sb.Append("type = \"");
        sb.Append(RendererAssetTypeName);
        sb.AppendLine("\"");
        AppendRendererSpecificConfig(sb);
        AppendRenderTargetSettings(sb);
        foreach (var feature in GetFeatureDescriptors())
        {
            if (!IsNativeBackedFeatureId(feature.Id))
            {
                if (feature.Enabled)
                    throw new InvalidOperationException(
                        $"Renderer feature '{feature.Id}' is unsupported.");
                continue;
            }

            sb.AppendLine();
            sb.AppendLine("[[features]]");
            sb.Append("id = \"");
            sb.Append(EscapeTomlString(feature.Id.Value));
            sb.AppendLine("\"");
            sb.Append("enabled = ");
            sb.AppendLine(feature.Enabled ? "true" : "false");
            AppendInlineSettings(sb, feature.Settings);
        }
        return sb.ToString();
    }

    protected virtual void AppendRendererSpecificConfig(StringBuilder sb)
    {
    }

    protected static void AppendDefaultFeature(StringBuilder sb, string id, string? settings = null)
    {
        sb.AppendLine();
        sb.AppendLine("[[features]]");
        sb.Append("id = \"");
        sb.Append(EscapeTomlString(id));
        sb.AppendLine("\"");
        sb.AppendLine("enabled = true");
        if (!string.IsNullOrWhiteSpace(settings))
        {
            sb.Append("settings = { ");
            sb.Append(settings);
            sb.AppendLine(" }");
        }
    }

    public void ApplyToNative() =>
        AcaciaRenderPipeline.ApplyRenderer(this);

    protected static string EscapeTomlString(string value) =>
        value.Replace("\\", "\\\\", StringComparison.Ordinal)
            .Replace("\"", "\\\"", StringComparison.Ordinal);

    protected void AppendRenderTargetSettings(StringBuilder sb)
    {
        sb.AppendLine();
        sb.AppendLine("[render_target]");
        sb.Append("render_scale = ");
        sb.AppendLine(render_scale.ToString("G7", CultureInfo.InvariantCulture));
        sb.Append("hdr_format = \"");
        sb.Append(ToTomlString(hdr_format));
        sb.AppendLine("\"");
        sb.Append("ldr_format = \"");
        sb.Append(ToTomlString(ldr_format));
        sb.AppendLine("\"");
        sb.Append("depth_format = \"");
        sb.Append(ToTomlString(depth_format));
        sb.AppendLine("\"");
        sb.Append("sample_count = ");
        sb.AppendLine(sample_count.ToString(CultureInfo.InvariantCulture));
    }

    private static string ToTomlString(AcaciaHdrRenderTargetFormat format) =>
        format switch
        {
            AcaciaHdrRenderTargetFormat.Rgba16Float => "rgba16_float",
            AcaciaHdrRenderTargetFormat.Rgba32Float => "rgba32_float",
            AcaciaHdrRenderTargetFormat.Rg11B10Ufloat => "rg11b10_ufloat",
            _ => throw new InvalidOperationException($"Unsupported HDR render target format '{format}'."),
        };

    private static string ToTomlString(AcaciaLdrRenderTargetFormat format) =>
        format switch
        {
            AcaciaLdrRenderTargetFormat.Rgba8UnormSrgb => "rgba8_unorm_srgb",
            AcaciaLdrRenderTargetFormat.Bgra8UnormSrgb => "bgra8_unorm_srgb",
            AcaciaLdrRenderTargetFormat.Rgba8Unorm => "rgba8_unorm",
            AcaciaLdrRenderTargetFormat.Bgra8Unorm => "bgra8_unorm",
            _ => throw new InvalidOperationException($"Unsupported LDR render target format '{format}'."),
        };

    private static string ToTomlString(AcaciaDepthRenderTargetFormat format) =>
        format switch
        {
            AcaciaDepthRenderTargetFormat.Depth32Float => "depth32_float",
            AcaciaDepthRenderTargetFormat.Depth24Plus => "depth24_plus",
            AcaciaDepthRenderTargetFormat.Depth24PlusStencil8 => "depth24_plus_stencil8",
            _ => throw new InvalidOperationException($"Unsupported depth render target format '{format}'."),
        };

    private static void AppendInlineSettings(
        StringBuilder sb,
        IReadOnlyList<AcaciaRenderFeatureSetting> settings)
    {
        if (settings.Count == 0)
            return;

        sb.Append("settings = { ");
        for (int i = 0; i < settings.Count; i++)
        {
            if (i > 0)
                sb.Append(", ");

            sb.Append(settings[i].Key);
            sb.Append(" = ");
            sb.Append(settings[i].TomlValue);
        }
        sb.AppendLine(" }");
    }
}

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

public sealed class AcaciaSkyboxFeature : AcaciaRenderer3DFeatureAsset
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

internal sealed class AcaciaHizFeature : AcaciaRenderer3DFeatureAsset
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

public sealed class AcaciaTonemapFeature : AcaciaRendererFeatureAsset
{
    [SerializeField]
    [Group("Tonemap")]
    [InspectorName("Exposure")]
    [InspectorOrder(10)]
    internal float exposure = 1.0f;
    [SerializeField]
    [InspectorName("Contrast")]
    [InspectorOrder(11)]
    [EndGroup]
    internal float contrast = 1.0f;

    public float Exposure { get => exposure; set => exposure = value; }
    public float Contrast { get => contrast; set => contrast = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Tonemap;
    public override string DisplayName => "Tonemap";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(exposure), Exposure),
            Setting(nameof(contrast), Contrast),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Exposure) || Exposure < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(exposure), "must be finite and non-negative.");
        if (!IsFinite(Contrast) || Contrast < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(contrast), "must be finite and non-negative.");
    }
}

public sealed class AcaciaRender2DFeature : AcaciaRenderer2DFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Render2D;
    public override string DisplayName => "2D Renderer";
}

public sealed class AcaciaUiOverlayFeature : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UiOverlay;
    public override string DisplayName => "UI Overlay";
}

public sealed class AcaciaUiScreenCameraFeature : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UiScreenCamera;
    public override string DisplayName => "UI Screen Camera";
}

public sealed class AcaciaUiWorldSpaceFeature : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UiWorldSpace;
    public override string DisplayName => "UI World Space";
}

public sealed class AcaciaCompositeFeature : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Composite;
    public override string DisplayName => "Composite";
}

internal sealed class AcaciaGpuCullFeature : AcaciaRenderer3DFeatureAsset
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

public sealed class AcaciaIndirectDrawFeature : AcaciaRenderer3DFeatureAsset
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
internal sealed class AcaciaSkinnedMeshFeature : AcaciaRenderer3DFeatureAsset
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

/// <summary>Runtime access to the native Acacia render pipeline feature list.</summary>
public static class AcaciaRenderPipeline
{
    private delegate int FeatureStringReader(int index, IntPtr outBuffer, int bufferLength);

    public static int FeatureCount => NativeMethods.acacia_render_pipeline_get_feature_count();

    public static void ApplyRenderer(AcaciaRendererAsset renderer)
    {
        ArgumentNullException.ThrowIfNull(renderer);
        var errors = renderer.Validate()
            .Where(diagnostic => diagnostic.Severity == AcaciaRenderPipelineDiagnosticSeverity.Error)
            .ToArray();
        if (errors.Length > 0)
        {
            var message = string.Join(
                Environment.NewLine,
                errors.Select(error => $"{error.Code}: {error.Message}"));
            throw new InvalidOperationException($"Renderer asset is invalid:{Environment.NewLine}{message}");
        }

        ApplyConfigToml(renderer.ToPipelineConfigToml());
    }

    /// <summary>
    /// Merge the authored renderer asset additively into the plugin-assembled
    /// runtime pipeline (validating, then layering authored features on top of
    /// the live baseline) instead of replacing it wholesale.
    /// </summary>
    public static void ApplyRendererAdditive(AcaciaRendererAsset renderer)
    {
        ArgumentNullException.ThrowIfNull(renderer);
        var errors = renderer.ValidateForAdditiveMerge()
            .Where(diagnostic => diagnostic.Severity == AcaciaRenderPipelineDiagnosticSeverity.Error)
            .ToArray();
        if (errors.Length > 0)
        {
            var message = string.Join(
                Environment.NewLine,
                errors.Select(error => $"{error.Code}: {error.Message}"));
            throw new InvalidOperationException($"Renderer asset is invalid:{Environment.NewLine}{message}");
        }

        ApplyConfigTomlAdditive(renderer.ToPipelineConfigToml());
    }

    /// <summary>
    /// Apply the project's configured camera renderer asset additively on top
    /// of the plugin-built pipeline. A clean no-op when the project has no
    /// renderer configured for the requested source; a loud failure when one is
    /// configured but cannot be loaded or merged. Invoked once at startup by the runtime.
    /// </summary>
    public static void ApplyProjectSettings(AcaciaRenderSourceKind sourceKind)
    {
        var renderer = TryLoadProjectCameraRenderer(sourceKind);
        if (renderer is null)
            return;
        ApplyRendererAdditive(renderer);
    }

    public static void ApplyDefaultForward(bool includeUi = true) =>
        ApplyConfigToml(AcaciaRenderer3DAsset.CreateForwardDefaultConfigToml(includeUi));

    public static void ApplyDefaultForwardPlus(bool includeUi = true) =>
        ApplyConfigToml(AcaciaRenderer3DAsset.CreateForwardPlusDefaultConfigToml(includeUi));

    public static void ApplyDefaultDeferred(bool includeUi = true) =>
        ApplyConfigToml(AcaciaRenderer3DAsset.CreateDeferredDefaultConfigToml(includeUi));

    public static void ApplyDefault2D(bool includeUi = true) =>
        ApplyConfigToml(AcaciaRenderer2DAsset.CreateDefaultConfigToml(includeUi));

    public static AcaciaRendererAsset LoadProjectCameraRenderer(AcaciaRenderSourceKind sourceKind)
    {
        var renderer = TryLoadProjectCameraRenderer(sourceKind);
        if (renderer is null)
            throw new InvalidOperationException(
                $"Project render pipeline has no default {sourceKind} renderer assigned.");
        return renderer;
    }

    /// <summary>
    /// Load the project's configured renderer asset, or <c>null</c> when the
    /// project has no default renderer assigned. Throws when a renderer is
    /// configured but cannot be loaded -- the startup merge surfaces that as a
    /// hard failure rather than a silent skip.
    /// </summary>
    public static AcaciaRendererAsset? TryLoadProjectCameraRenderer(AcaciaRenderSourceKind sourceKind)
    {
        var settings = ProjectSettings.Get<AcaciaRenderPipelineAsset>();
        return sourceKind switch
        {
            AcaciaRenderSourceKind.Camera3D => LoadProjectCameraRenderer(
                settings.DefaultCamera3DRenderer,
                sourceKind),
            AcaciaRenderSourceKind.Camera2D => LoadProjectCameraRenderer(
                settings.DefaultCamera2DRenderer,
                sourceKind),
            _ => throw new ArgumentOutOfRangeException(nameof(sourceKind), sourceKind, null),
        };
    }

    private static AcaciaRendererAsset? LoadProjectCameraRenderer<T>(
        AssetRef<T> rendererRef,
        AcaciaRenderSourceKind sourceKind) where T : AcaciaRendererAsset
    {
        if (rendererRef.IsEmpty)
            return null;

        using var handle = Assets.Load(rendererRef);
        if (!handle.IsLoaded)
        {
            var error = handle.Error ?? "Unknown asset load failure.";
            throw new InvalidOperationException(
                $"Project render pipeline {sourceKind} renderer '{rendererRef}' failed to load: {error}");
        }

        return handle.Asset;
    }

    internal static void ApplyConfigToml(string configToml)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(configToml);

        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(configToml);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_render_pipeline_apply_config(
                    (IntPtr)ptr,
                    bytes.Length);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe("Failed to apply render pipeline config", status));
                }
            }
        }
    }

    internal static void ApplyConfigTomlAdditive(string configToml)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(configToml);

        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(configToml);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_render_pipeline_apply_config_additive(
                    (IntPtr)ptr,
                    bytes.Length);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            "Failed to merge authored render pipeline config", status));
                }
            }
        }
    }

    public static AcaciaRenderPipelineFeatureInfo? GetFeature(int index)
    {
        if (index < 0 || index >= FeatureCount)
            return null;

        var id = ReadFeatureString(index, NativeMethods.acacia_render_pipeline_get_feature_id);
        var name = ReadFeatureString(index, NativeMethods.acacia_render_pipeline_get_feature_name);
        if (id == null || name == null)
            return null;

        var enabled = RuntimeReferenceGuards.ReadBoolByte(
            NativeMethods.acacia_render_pipeline_get_feature_enabled(index),
            nameof(AcaciaRenderPipelineFeatureInfo.Enabled));
        return new AcaciaRenderPipelineFeatureInfo(index, new AcaciaRenderFeatureId(id), name, enabled);
    }

    public static IReadOnlyList<AcaciaRenderPipelineFeatureInfo> GetFeatures()
    {
        int count = FeatureCount;
        var result = new List<AcaciaRenderPipelineFeatureInfo>(count);
        for (int i = 0; i < count; i++)
        {
            var info = GetFeature(i);
            if (info.HasValue)
                result.Add(info.Value);
        }
        return result;
    }

    public static void SetFeatureEnabled(AcaciaRenderFeatureId id, bool enabled)
    {
        if (id.IsEmpty)
            throw new ArgumentException("Render feature ID cannot be empty.", nameof(id));

        var bytes = RuntimeReferenceGuards.GetUtf8Bytes(id.Value, nameof(id));
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_render_pipeline_set_feature_enabled(
                    (IntPtr)ptr,
                    bytes.Length,
                    enabled ? (byte)1 : (byte)0);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"Failed to set render feature '{id}'", status));
                }
            }
        }
    }

    private static string? ReadFeatureString(int index, FeatureStringReader reader)
    {
        int required = reader(index, IntPtr.Zero, 0);
        if (required == 0)
            return null;
        if (required < 0)
            required = -required;

        var bytes = new byte[required];
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                int written = reader(index, (IntPtr)ptr, bytes.Length);
                if (written <= 0)
                    return null;
                return RuntimeReferenceGuards.GetUtf8String(bytes.AsSpan(0, written));
            }
        }
    }
}

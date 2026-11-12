#nullable enable
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Acacia.Engine.Rendering2D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
using Acacia.Engine.Rendering3D;
#endif

using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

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
    internal const string LightClusters = "acacia::light_clusters";
    internal const string GBuffer = "acacia::gbuffer";
    internal const string DepthCopy = "acacia::depth_copy";
    internal const string Decals = "acacia::decals";
    internal const string Volumetric = "acacia::volumetric";
    internal const string Ssao = "acacia::ssao";
    internal const string ContactShadows = "acacia::contact_shadows";
    internal const string DeferredLighting = "acacia::deferred_lighting";
    internal const string Subsurface = "acacia::subsurface";
    internal const string Sky = "acacia::sky";
    internal const string HizBuild = "acacia::hiz_build";
    internal const string Ssr = "acacia::ssr";
    internal const string DepthOfField = "acacia::depth_of_field";
    internal const string MotionBlur = "acacia::motion_blur";
    internal const string TemporalAntiAliasing = "acacia::temporal_aa";
    internal const string Bloom = "acacia::bloom";
    internal const string ColorGrading = "acacia::color_grading";
    internal const string AntiAliasing = "acacia::anti_aliasing";
    internal const string Tonemap = "acacia::tonemap";
    internal const string Sprites = "acacia::sprites";
    internal const string WorldSprites = "acacia::world_sprites";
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
    public static AcaciaRenderFeatureId LightClusters { get; } = new(AcaciaRenderFeatureIdValues.LightClusters);
    public static AcaciaRenderFeatureId GBuffer { get; } = new(AcaciaRenderFeatureIdValues.GBuffer);
    public static AcaciaRenderFeatureId DepthCopy { get; } = new(AcaciaRenderFeatureIdValues.DepthCopy);
    public static AcaciaRenderFeatureId Decals { get; } = new(AcaciaRenderFeatureIdValues.Decals);
    public static AcaciaRenderFeatureId Volumetric { get; } = new(AcaciaRenderFeatureIdValues.Volumetric);
    public static AcaciaRenderFeatureId Ssao { get; } = new(AcaciaRenderFeatureIdValues.Ssao);
    public static AcaciaRenderFeatureId ContactShadows { get; } = new(AcaciaRenderFeatureIdValues.ContactShadows);
    public static AcaciaRenderFeatureId DeferredLighting { get; } = new(AcaciaRenderFeatureIdValues.DeferredLighting);
    public static AcaciaRenderFeatureId Subsurface { get; } = new(AcaciaRenderFeatureIdValues.Subsurface);
    public static AcaciaRenderFeatureId Sky { get; } = new(AcaciaRenderFeatureIdValues.Sky);
    internal static AcaciaRenderFeatureId HizBuild { get; } = new(AcaciaRenderFeatureIdValues.HizBuild);
    internal static AcaciaRenderFeatureId Ssr { get; } = new(AcaciaRenderFeatureIdValues.Ssr);
    public static AcaciaRenderFeatureId DepthOfField { get; } = new(AcaciaRenderFeatureIdValues.DepthOfField);
    public static AcaciaRenderFeatureId MotionBlur { get; } = new(AcaciaRenderFeatureIdValues.MotionBlur);
    public static AcaciaRenderFeatureId TemporalAntiAliasing { get; } = new(AcaciaRenderFeatureIdValues.TemporalAntiAliasing);
    public static AcaciaRenderFeatureId Bloom { get; } = new(AcaciaRenderFeatureIdValues.Bloom);
    public static AcaciaRenderFeatureId ColorGrading { get; } = new(AcaciaRenderFeatureIdValues.ColorGrading);
    public static AcaciaRenderFeatureId AntiAliasing { get; } = new(AcaciaRenderFeatureIdValues.AntiAliasing);
    public static AcaciaRenderFeatureId Tonemap { get; } = new(AcaciaRenderFeatureIdValues.Tonemap);
    public static AcaciaRenderFeatureId Sprites { get; } = new(AcaciaRenderFeatureIdValues.Sprites);
    public static AcaciaRenderFeatureId WorldSprites { get; } = new(AcaciaRenderFeatureIdValues.WorldSprites);
    public static AcaciaRenderFeatureId UiOverlay { get; } = new(AcaciaRenderFeatureIdValues.UiOverlay);
    public static AcaciaRenderFeatureId UiScreenCamera { get; } = new(AcaciaRenderFeatureIdValues.UiScreenCamera);
    public static AcaciaRenderFeatureId UiWorldSpace { get; } = new(AcaciaRenderFeatureIdValues.UiWorldSpace);
    public static AcaciaRenderFeatureId Composite { get; } = new(AcaciaRenderFeatureIdValues.Composite);
    internal static AcaciaRenderFeatureId GpuCull { get; } = new(AcaciaRenderFeatureIdValues.GpuCull);
    public static AcaciaRenderFeatureId IndirectDraw { get; } = new(AcaciaRenderFeatureIdValues.IndirectDraw);
    internal static AcaciaRenderFeatureId SkinnedMeshes { get; } = new(AcaciaRenderFeatureIdValues.SkinnedMeshes);
}

/// <summary>A native renderer feature setting key/value pair.</summary>
internal readonly record struct AcaciaRenderFeatureSetting(string Key, object Value);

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
[IgnoreUnknownKeys]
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

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    [SerializeField]
    [Group("Camera Exposure")]
    [InspectorName("Default Camera3D Exposure Mode")]
    [InspectorOrder(2)]
    [Tooltip("Exposure mode of each Camera3D that does not choose one.")]
    internal ExposureMode default_camera3d_exposure_mode = ExposureMode.Fixed;
#endif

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

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    /// <summary>
    /// The exposure mode of each <see cref="Cameras3D.Camera3D"/> whose own
    /// <see cref="Cameras3D.Camera3D.ExposureMode"/> is null. Fixed unless the project sets one.
    /// </summary>
    public ExposureMode DefaultCamera3DExposureMode
    {
        get => default_camera3d_exposure_mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            default_camera3d_exposure_mode = value;
        }
    }

    public AssetRef<AcaciaRendererAsset3D> DefaultCameraRenderer3D
    {
        get => string.IsNullOrWhiteSpace(default_camera3d_renderer)
            ? AssetRef<AcaciaRendererAsset3D>.Empty
            : AssetRef<AcaciaRendererAsset3D>.Parse(default_camera3d_renderer);
        set => default_camera3d_renderer = value.IsEmpty ? "" : value.Id.ToString();
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    public AssetRef<AcaciaRendererAsset2D> DefaultCameraRenderer2D
    {
        get => string.IsNullOrWhiteSpace(default_camera2d_renderer)
            ? AssetRef<AcaciaRendererAsset2D>.Empty
            : AssetRef<AcaciaRendererAsset2D>.Parse(default_camera2d_renderer);
        set => default_camera2d_renderer = value.IsEmpty ? "" : value.Id.ToString();
    }
#endif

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
        if (!float.IsFinite(render_scale) || render_scale <= 0.0f)
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP100",
                "Render pipeline render_scale must be finite and greater than zero."));
        }
        if (sample_count is not (1 or 2 or 4 or 8))
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP100",
                "Render pipeline sample_count must be 1, 2, 4, or 8."));
        }

        if (string.IsNullOrWhiteSpace(default_camera3d_renderer)
            && string.IsNullOrWhiteSpace(default_camera2d_renderer))
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP001",
                "Render pipeline asset must assign at least one default camera renderer asset."));
            return diagnostics;
        }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
        ValidateDefaultRenderer(DefaultCameraRenderer3D, "Camera3D", default_camera3d_renderer, diagnostics);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
        ValidateDefaultRenderer(DefaultCameraRenderer2D, "Camera2D", default_camera2d_renderer, diagnostics);
#endif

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

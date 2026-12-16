#nullable enable
using Acacia.Engine.Serialization;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Acacia.Engine.Rendering2D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
using Acacia.Engine.Rendering3D;
#endif

namespace Acacia.Engine.Rendering;

/// <summary>Project-level Acacia render pipeline asset.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("render_pipeline")]
public class AcaciaRenderPipelineAsset : AcaciaDataAsset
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
    internal HdrRenderTargetFormat hdr_format = HdrRenderTargetFormat.Rgba16Float;

    [SerializeField]
    [InspectorName("LDR Format")]
    [InspectorOrder(12)]
    internal LdrRenderTargetFormat ldr_format = LdrRenderTargetFormat.Rgba8UnormSrgb;

    [SerializeField]
    [InspectorName("Depth Format")]
    [InspectorOrder(13)]
    internal DepthRenderTargetFormat depth_format = DepthRenderTargetFormat.Depth32Float;

    [SerializeField]
    [InspectorName("MSAA Samples")]
    [InspectorOrder(14)]
    internal int sample_count = 1;

    public float RenderScale
    {
        get => render_scale;
        set => render_scale = value;
    }

    internal HdrRenderTargetFormat HdrFormat
    {
        get => hdr_format;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            hdr_format = value;
        }
    }

    internal LdrRenderTargetFormat LdrFormat
    {
        get => ldr_format;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ldr_format = value;
        }
    }

    internal DepthRenderTargetFormat DepthFormat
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

    public MsaaSampleCount MsaaSampleCount
    {
        get => (MsaaSampleCount)sample_count;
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

    public AssetRef<AcaciaRenderer3DAsset> DefaultCameraRenderer3D
    {
        get =>
            string.IsNullOrWhiteSpace(default_camera3d_renderer)
                ? AssetRef<AcaciaRenderer3DAsset>.Empty
                : AssetRef<AcaciaRenderer3DAsset>.Parse(default_camera3d_renderer);
        set => default_camera3d_renderer = value.IsEmpty ? "" : value.Id.ToString();
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    public AssetRef<AcaciaRenderer2DAsset> DefaultCameraRenderer2D
    {
        get =>
            string.IsNullOrWhiteSpace(default_camera2d_renderer)
                ? AssetRef<AcaciaRenderer2DAsset>.Empty
                : AssetRef<AcaciaRenderer2DAsset>.Parse(default_camera2d_renderer);
        set => default_camera2d_renderer = value.IsEmpty ? "" : value.Id.ToString();
    }
#endif

    public AssetRef<AcaciaRendererAsset> DefaultRendererFor(CameraSourceKind sourceKind)
    {
        return sourceKind switch
        {
            CameraSourceKind.Camera3D => string.IsNullOrWhiteSpace(default_camera3d_renderer)
                ? AssetRef<AcaciaRendererAsset>.Empty
                : AssetRef<AcaciaRendererAsset>.Parse(default_camera3d_renderer),
            CameraSourceKind.Camera2D => string.IsNullOrWhiteSpace(default_camera2d_renderer)
                ? AssetRef<AcaciaRendererAsset>.Empty
                : AssetRef<AcaciaRendererAsset>.Parse(default_camera2d_renderer),
            _ => throw new ArgumentOutOfRangeException(nameof(sourceKind), sourceKind, null),
        };
    }

    internal IReadOnlyList<AcaciaRenderPipelineDiagnostic> Validate()
    {
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        if (!float.IsFinite(render_scale) || render_scale <= 0.0f)
        {
            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP100",
                    "Render pipeline render_scale must be finite and greater than zero."
                )
            );
        }
        if (sample_count is not (1 or 2 or 4 or 8))
        {
            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP100",
                    "Render pipeline sample_count must be 1, 2, 4, or 8."
                )
            );
        }

        if (
            string.IsNullOrWhiteSpace(default_camera3d_renderer) && string.IsNullOrWhiteSpace(default_camera2d_renderer)
        )
        {
            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP001",
                    "Render pipeline asset must assign at least one default camera renderer asset."
                )
            );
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
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
        where T : AcaciaRendererAsset
    {
        if (rendererRef.IsEmpty)
            return;

        using var handle = Assets.Load(rendererRef);
        if (!handle.IsLoaded)
        {
            var error = handle.Error ?? "Unknown asset load failure.";
            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP002",
                    $"Default {label} renderer asset '{serializedValue}' failed to load: {error}"
                )
            );
            return;
        }

        diagnostics.AddRange(handle.Asset.Validate());
    }
}

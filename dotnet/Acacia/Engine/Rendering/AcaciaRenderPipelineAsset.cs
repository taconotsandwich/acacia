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
[NoRustTwin(
    "Authoring pipeline asset; Rust AcaciaRenderPipelineAsset is engine settings outside script, while "
        + "AcaciaRenderPipeline pairs with the Rust AcaciaRenderPipeline trait."
)]
public class AcaciaRenderPipelineAsset : AcaciaDataAsset
{
    [SerializeField]
    [InspectorName("Default Camera3D Renderer")]
    [InspectorOrder(0)]
    [Tooltip("Renderer asset used by Camera3D sources at project startup.")]
    private string _defaultCamera3dRenderer = "";

    [SerializeField]
    [InspectorName("Default Camera2D Renderer")]
    [InspectorOrder(1)]
    [Tooltip("Renderer asset used by Camera2D sources when the 2D compositor is active.")]
    private string _defaultCamera2dRenderer = "";

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    [SerializeField]
    [Group("Camera Exposure")]
    [InspectorName("Default Camera3D Exposure Mode")]
    [InspectorOrder(2)]
    [Tooltip("Exposure mode of each Camera3D that does not choose one.")]
    private ExposureMode _defaultCamera3dExposureMode = ExposureMode.Fixed;
#endif

    [SerializeField]
    [Group("Target")]
    [InspectorName("Render Scale")]
    [InspectorOrder(10)]
    [Range(0.1f, 4.0f)]
    private float _renderScale = 1.0f;

    [SerializeField]
    [InspectorName("HDR Format")]
    [InspectorOrder(11)]
    private HdrRenderTargetFormat _hdrFormat = HdrRenderTargetFormat.Rgba16Float;

    [SerializeField]
    [InspectorName("LDR Format")]
    [InspectorOrder(12)]
    private LdrRenderTargetFormat _ldrFormat = LdrRenderTargetFormat.Rgba8UnormSrgb;

    [SerializeField]
    [InspectorName("Depth Format")]
    [InspectorOrder(13)]
    private DepthRenderTargetFormat _depthFormat = DepthRenderTargetFormat.Depth32Float;

    [SerializeField]
    [InspectorName("MSAA Samples")]
    [InspectorOrder(14)]
    private int _sampleCount = 1;

    [SerializeField]
    [Group("Quality Levels")]
    [InspectorName("Quality Levels")]
    [InspectorOrder(20)]
    [Tooltip("Levels a game draws at in place of these settings, lowest first; each changes only what it sets.")]
    private AcaciaRenderQualityLevel[] _qualityLevels = [];

    public float RenderScale
    {
        get => _renderScale;
        set => _renderScale = value;
    }

    internal HdrRenderTargetFormat HdrFormat
    {
        get => _hdrFormat;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _hdrFormat = value;
        }
    }

    internal LdrRenderTargetFormat LdrFormat
    {
        get => _ldrFormat;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _ldrFormat = value;
        }
    }

    internal DepthRenderTargetFormat DepthFormat
    {
        get => _depthFormat;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _depthFormat = value;
        }
    }

    public int SampleCount
    {
        get => _sampleCount;
        set
        {
            if (value is not (1 or 2 or 4 or 8))
                throw new ArgumentOutOfRangeException(nameof(value), value, "SampleCount must be 1, 2, 4, or 8.");
            _sampleCount = value;
        }
    }

    public MsaaSampleCount MsaaSampleCount
    {
        get => (MsaaSampleCount)_sampleCount;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _sampleCount = (int)value;
        }
    }

    /// <summary>
    /// The levels a game draws at in place of these settings, lowest first. Without any it always draws with
    /// these; <see cref="AcaciaRenderPipeline.QualityLevel"/> selects one by its index.
    /// </summary>
    public IReadOnlyList<AcaciaRenderQualityLevel> QualityLevels
    {
        get => _qualityLevels;
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            if (value.Any(level => level is null))
                throw new ArgumentException("A quality level cannot be null.", nameof(value));
            _qualityLevels = value.ToArray();
        }
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    /// <summary>
    /// The exposure mode of each <see cref="Cameras3D.Camera3D"/> whose own
    /// <see cref="Cameras3D.Camera3D.ExposureMode"/> is null. Fixed unless the project sets one.
    /// </summary>
    public ExposureMode DefaultCamera3DExposureMode
    {
        get => _defaultCamera3dExposureMode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _defaultCamera3dExposureMode = value;
        }
    }

    public AssetRef<AcaciaRenderer3DAsset> DefaultCameraRenderer3D
    {
        get =>
            string.IsNullOrWhiteSpace(_defaultCamera3dRenderer)
                ? AssetRef<AcaciaRenderer3DAsset>.Empty
                : AssetRef<AcaciaRenderer3DAsset>.Parse(_defaultCamera3dRenderer);
        set => _defaultCamera3dRenderer = value.IsEmpty ? "" : value.Id.ToString();
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    public AssetRef<AcaciaRenderer2DAsset> DefaultCameraRenderer2D
    {
        get =>
            string.IsNullOrWhiteSpace(_defaultCamera2dRenderer)
                ? AssetRef<AcaciaRenderer2DAsset>.Empty
                : AssetRef<AcaciaRenderer2DAsset>.Parse(_defaultCamera2dRenderer);
        set => _defaultCamera2dRenderer = value.IsEmpty ? "" : value.Id.ToString();
    }
#endif

    public AssetRef<AcaciaRendererAsset> DefaultRendererFor(CameraSourceKind sourceKind)
    {
        return sourceKind switch
        {
            CameraSourceKind.Camera3D => string.IsNullOrWhiteSpace(_defaultCamera3dRenderer)
                ? AssetRef<AcaciaRendererAsset>.Empty
                : AssetRef<AcaciaRendererAsset>.Parse(_defaultCamera3dRenderer),
            CameraSourceKind.Camera2D => string.IsNullOrWhiteSpace(_defaultCamera2dRenderer)
                ? AssetRef<AcaciaRendererAsset>.Empty
                : AssetRef<AcaciaRendererAsset>.Parse(_defaultCamera2dRenderer),
            _ => throw new ArgumentOutOfRangeException(nameof(sourceKind), sourceKind, null),
        };
    }

    /// <summary>
    /// Create the runtime <see cref="AcaciaRenderPipeline"/> instance for this asset.
    /// Override in a subclass to customize per-frame rendering.
    /// </summary>
    protected virtual AcaciaRenderPipeline CreatePipeline() => new(this);

    internal AcaciaRenderPipeline CreatePipelineInstance()
    {
        var pipeline = CreatePipeline();
        if (pipeline is null)
            throw new InvalidOperationException($"{GetType().FullName}.CreatePipeline() returned null.");
        return pipeline;
    }

    internal IReadOnlyList<AcaciaRenderPipelineDiagnostic> Validate()
    {
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        if (!float.IsFinite(_renderScale) || _renderScale <= 0.0f)
        {
            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP100",
                    "Render pipeline render_scale must be finite and greater than zero."
                )
            );
        }
        if (_sampleCount is not (1 or 2 or 4 or 8))
        {
            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP100",
                    "Render pipeline sample_count must be 1, 2, 4, or 8."
                )
            );
        }
        for (int index = 0; index < _qualityLevels.Length; index++)
        {
            var level = _qualityLevels[index];
            if (level.RenderScale is { } scale && (!float.IsFinite(scale) || scale <= 0.0f))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
                        "ACRP100",
                        $"Render pipeline quality_levels[{index}].render_scale must be finite and greater than zero."
                    )
                );
            }
            if (level.SampleCount is { } count && count is not (1 or 2 or 4 or 8))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
                        "ACRP100",
                        $"Render pipeline quality_levels[{index}].sample_count must be 1, 2, 4, or 8."
                    )
                );
            }
        }

        if (string.IsNullOrWhiteSpace(_defaultCamera3dRenderer) && string.IsNullOrWhiteSpace(_defaultCamera2dRenderer))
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
        ValidateDefaultRenderer(DefaultCameraRenderer3D, "Camera3D", _defaultCamera3dRenderer, diagnostics);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
        ValidateDefaultRenderer(DefaultCameraRenderer2D, "Camera2D", _defaultCamera2dRenderer, diagnostics);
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

    internal static AcaciaRendererAsset LoadProjectCameraRenderer(CameraSourceKind sourceKind)
    {
        var renderer = TryLoadProjectCameraRenderer(sourceKind);
        if (renderer is null)
            throw new InvalidOperationException(
                $"Project render pipeline has no default {sourceKind} renderer assigned."
            );
        return renderer;
    }

    /// <summary>
    /// Load the project's configured renderer asset, or <c>null</c> when the
    /// project has no default renderer assigned. Throws when a renderer is
    /// configured but cannot be loaded -- the startup merge surfaces that as a
    /// hard failure rather than a silent skip.
    /// </summary>
    internal static AcaciaRendererAsset? TryLoadProjectCameraRenderer(CameraSourceKind sourceKind)
    {
        var settings = ProjectSettings.Get<AcaciaRenderPipelineAsset>();
        return sourceKind switch
        {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
            CameraSourceKind.Camera3D => LoadProjectCameraRenderer(settings.DefaultCameraRenderer3D, sourceKind),
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
            CameraSourceKind.Camera2D => LoadProjectCameraRenderer(settings.DefaultCameraRenderer2D, sourceKind),
#endif
            _ => throw new ArgumentOutOfRangeException(nameof(sourceKind), sourceKind, null),
        };
    }

    private static AcaciaRendererAsset? LoadProjectCameraRenderer<T>(
        AssetRef<T> rendererRef,
        CameraSourceKind sourceKind
    )
        where T : AcaciaRendererAsset
    {
        if (rendererRef.IsEmpty)
            return null;

        using var handle = Assets.Load(rendererRef);
        if (!handle.IsLoaded)
        {
            var error = handle.Error ?? "Unknown asset load failure.";
            throw new InvalidOperationException(
                $"Project render pipeline {sourceKind} renderer '{rendererRef}' failed to load: {error}"
            );
        }

        return handle.Asset;
    }
}

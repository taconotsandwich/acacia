#nullable enable
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering2D;

[NoRustTwin("Authoring 2D renderer asset; the Rust AcaciaRenderer2D only types a camera's reference to it.")]
[AssetCatalogType(CatalogKey)]
public sealed class AcaciaRenderer2DAsset : AcaciaRendererAsset
{
    /// <summary>The <c>type</c> value of its <c>.acaciadata</c> documents.</summary>
    internal const string CatalogKey = "acacia.render.renderer2d";

    [SerializeField]
    [Group("Renderer")]
    [InspectorName("Isometric Angle")]
    [InspectorOrder(0)]
    [Range(0.0f, 90.0f)]
    private float _isometricAngle = 45.0f;

    [SerializeField]
    [InspectorName("Pixels Per Unit")]
    [InspectorOrder(1)]
    private float _pixelsPerUnit = 100.0f;

    [SerializeField]
    [InspectorName("Pixel Snap Mode")]
    [InspectorOrder(2)]
    private PixelSnapMode _pixelSnapMode = PixelSnapMode.None;

    [SerializeField]
    [InspectorName("Upscale Filter")]
    [InspectorOrder(3)]
    private PixelUpscaleFilter _upscaleFilter = PixelUpscaleFilter.Nearest;

    public float IsometricAngle
    {
        get => _isometricAngle;
        set => _isometricAngle = value;
    }

    public float PixelsPerUnit
    {
        get => _pixelsPerUnit;
        set => _pixelsPerUnit = value;
    }

    /// <summary>
    /// Project-wide default pixel snapping mode for 2D cameras whose
    /// <see cref="Camera2D.PixelSnapMode"/> is <see langword="null"/>.
    /// Applied from the active quality level's default 2D renderer asset (the
    /// project default 2D renderer, or the active quality level's default or
    /// substitution), following the same rule as <see cref="PixelsPerUnit"/>;
    /// settings on a non-default 2D renderer asset are not applied even when a
    /// camera selects it via <see cref="Camera2D.Renderer"/>.
    /// </summary>
    public PixelSnapMode PixelSnapMode
    {
        get => _pixelSnapMode;
        set => _pixelSnapMode = value;
    }

    /// <summary>
    /// Project-wide default virtual-target upscale filter for 2D cameras whose
    /// <see cref="Camera2D.UpscaleFilter"/> is <see langword="null"/>.
    /// Applied from the active quality level's default 2D renderer asset (the
    /// project default 2D renderer, or the active quality level's default or
    /// substitution), following the same rule as <see cref="PixelsPerUnit"/>;
    /// settings on a non-default 2D renderer asset are not applied even when a
    /// camera selects it via <see cref="Camera2D.Renderer"/>.
    /// </summary>
    public PixelUpscaleFilter UpscaleFilter
    {
        get => _upscaleFilter;
        set => _upscaleFilter = value;
    }

    protected override string RendererAssetTypeName => CatalogKey;
    protected override bool IsRenderer2D => true;
    internal override IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds =>
        new[] { AcaciaRenderFeatureIds.Sprites, AcaciaRenderFeatureIds.Composite };

    internal override void ValidateRendererSettings(List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!float.IsFinite(_isometricAngle) || _isometricAngle < 0.0f || _isometricAngle > 90.0f)
        {
            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP110",
                    $"Renderer isometric_angle must be finite and within [0, 90] degrees; got {_isometricAngle}."
                )
            );
        }

        if (!float.IsFinite(_pixelsPerUnit) || _pixelsPerUnit <= 0.0f)
        {
            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP111",
                    $"Renderer pixels_per_unit must be finite and greater than 0; got {_pixelsPerUnit}."
                )
            );
        }

        if (!Enum.IsDefined(_pixelSnapMode))
        {
            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP112",
                    $"Renderer pixel_snap_mode must be a defined PixelSnapMode; got {_pixelSnapMode}."
                )
            );
        }

        if (!Enum.IsDefined(_upscaleFilter))
        {
            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP113",
                    $"Renderer upscale_filter must be a defined PixelUpscaleFilter; got {_upscaleFilter}."
                )
            );
        }
    }

    protected override void AddRendererSpecificConfig(Dictionary<string, object> config)
    {
        config["settings"] = RendererSettings(_isometricAngle, _pixelsPerUnit, _pixelSnapMode, _upscaleFilter);
    }

    /// <summary>The 2D camera kind's renderer settings, as the native renderer config holds them.</summary>
    private static Dictionary<string, object> RendererSettings(
        float isometricAngle,
        float pixelsPerUnit,
        PixelSnapMode pixelSnapMode,
        PixelUpscaleFilter upscaleFilter
    ) =>
        new(StringComparer.Ordinal)
        {
            ["isometric_angle"] = isometricAngle,
            ["pixels_per_unit"] = pixelsPerUnit,
            ["pixel_snap_mode"] = (int)pixelSnapMode,
            ["upscale_filter"] = (int)upscaleFilter,
        };

    internal static byte[] CreateDefaultConfigPayload(bool includeUI = true)
    {
        var renderer = new AcaciaRenderer2DAsset();
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = CatalogKey,
            ["settings"] = RendererSettings(
                renderer.IsometricAngle,
                renderer.PixelsPerUnit,
                renderer.PixelSnapMode,
                renderer.UpscaleFilter
            ),
        };
        var features = new List<object>();
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Sprites);
        if (includeUI)
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UIWorldSpace);
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Composite);
        if (includeUI)
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UIOverlay);
        config["features"] = features;
        return BinaryValueWriter.EncodeTable(config);
    }
}

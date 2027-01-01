#nullable enable
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Acacia.Engine.Rendering2D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
using Acacia.Engine.Rendering3D;
#endif

namespace Acacia.Engine.Rendering;

/// <summary>
/// What one quality level changes of the <see cref="acacia.render.renderpipeline"/> it belongs to; everything it
/// leaves unset comes from the asset. Each default renderer it names replaces the asset's default of that camera
/// kind, a camera that names a renderer it substitutes draws with the substitute, and each render target value it
/// sets replaces the asset's. Automatic selection takes the last level whose minimum features the device has.
/// </summary>
[Serializable]
[NoRustTwin("Authoring quality-level asset entry; runtime quality selection uses Graphics.QualityLevel.")]
public sealed class AcaciaRenderQualityLevel
{
    [SerializeField]
    private string _defaultCamera3dRenderer = "";

    [SerializeField]
    private string _defaultCamera2dRenderer = "";

    [SerializeField]
    private Dictionary<string, string> _rendererSubstitutions = new(StringComparer.Ordinal);

    [SerializeField]
    private float? _renderScale;

    [SerializeField]
    private int? _sampleCount;

    [SerializeField]
    private HdrRenderTargetFormat? _hdrFormat;

    [SerializeField]
    private string[] _minimumFeatures = [];

    /// <summary>The render scale at this level, or null to keep the asset's.</summary>
    public float? RenderScale
    {
        get => _renderScale;
        set
        {
            if (value is { } scale && (!float.IsFinite(scale) || scale <= 0.0f))
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "RenderScale must be finite and greater than zero."
                );
            _renderScale = value;
        }
    }

    /// <summary>The MSAA sample count at this level, 1, 2, 4 or 8, or null to keep the asset's.</summary>
    public int? SampleCount
    {
        get => _sampleCount;
        set
        {
            if (value is { } count && count is not (1 or 2 or 4 or 8))
                throw new ArgumentOutOfRangeException(nameof(value), value, "SampleCount must be 1, 2, 4, or 8.");
            _sampleCount = value;
        }
    }

    internal HdrRenderTargetFormat? HdrFormat
    {
        get => _hdrFormat;
        set
        {
            if (value is { } format)
                EnumGuards.ThrowIfUndefined(format, nameof(value));
            _hdrFormat = value;
        }
    }

    /// <summary>
    /// The graphics features a device needs for automatic selection to take this level, by their native names
    /// such as <c>MULTI_DRAW_INDIRECT</c>.
    /// </summary>
    internal IReadOnlyList<string> MinimumFeatures
    {
        get => _minimumFeatures;
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            _minimumFeatures = value.ToArray();
        }
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    /// <summary>The renderer of Camera3D sources at this level, or empty to keep the asset's.</summary>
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
    /// <summary>The renderer of Camera2D sources at this level, or empty to keep the asset's.</summary>
    public AssetRef<AcaciaRenderer2DAsset> DefaultCameraRenderer2D
    {
        get =>
            string.IsNullOrWhiteSpace(_defaultCamera2dRenderer)
                ? AssetRef<AcaciaRenderer2DAsset>.Empty
                : AssetRef<AcaciaRenderer2DAsset>.Parse(_defaultCamera2dRenderer);
        set => _defaultCamera2dRenderer = value.IsEmpty ? "" : value.Id.ToString();
    }
#endif

    /// <summary>
    /// The renderer each camera that names <paramref name="renderer"/> draws with at this level, or empty when the
    /// level does not substitute it.
    /// </summary>
    public AssetRef<AcaciaRendererAsset> RendererSubstitutionFor(AssetRef<AcaciaRendererAsset> renderer)
    {
        if (renderer.IsEmpty)
            return AssetRef<AcaciaRendererAsset>.Empty;
        return
            _rendererSubstitutions.TryGetValue(renderer.Id.ToString(), out var substitute)
            && !string.IsNullOrWhiteSpace(substitute)
            ? AssetRef<AcaciaRendererAsset>.Parse(substitute)
            : AssetRef<AcaciaRendererAsset>.Empty;
    }

    /// <summary>
    /// Draw each camera that names <paramref name="renderer"/> with <paramref name="substitute"/> at this level, a
    /// renderer of the same camera kind; an empty substitute removes the substitution.
    /// </summary>
    public void SetRendererSubstitution(
        AssetRef<AcaciaRendererAsset> renderer,
        AssetRef<AcaciaRendererAsset> substitute
    )
    {
        if (renderer.IsEmpty)
            throw new ArgumentException("The substituted renderer cannot be empty.", nameof(renderer));
        var key = renderer.Id.ToString();
        if (substitute.IsEmpty)
            _rendererSubstitutions.Remove(key);
        else
            _rendererSubstitutions[key] = substitute.Id.ToString();
    }
}

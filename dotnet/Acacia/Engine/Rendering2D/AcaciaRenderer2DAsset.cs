#nullable enable
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering2D;

public sealed class AcaciaRenderer2DAsset : AcaciaRendererAsset
{
    [SerializeField]
    [Group("Renderer")]
    [InspectorName("Isometric Angle")]
    [InspectorOrder(0)]
    [Range(0.0f, 90.0f)]
    private float _isometricAngle = 45.0f;

    public float IsometricAngle
    {
        get => _isometricAngle;
        set => _isometricAngle = value;
    }

    protected override string RendererAssetTypeName => nameof(AcaciaRenderer2DAsset);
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
    }

    protected override void AddRendererSpecificConfig(Dictionary<string, object> config)
    {
        config["settings"] = RendererSettings(_isometricAngle);
    }

    /// <summary>The 2D camera kind's renderer settings, as the native renderer config holds them.</summary>
    private static Dictionary<string, object> RendererSettings(float isometricAngle) =>
        new(StringComparer.Ordinal) { ["isometric_angle"] = isometricAngle };

    internal static byte[] CreateDefaultConfigPayload(bool includeUI = true)
    {
        var renderer = new AcaciaRenderer2DAsset();
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = nameof(AcaciaRenderer2DAsset),
            ["settings"] = RendererSettings(renderer.IsometricAngle),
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

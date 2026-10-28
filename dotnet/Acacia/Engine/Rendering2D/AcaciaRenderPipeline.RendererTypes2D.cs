#nullable enable
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering2D;

public sealed class AcaciaRendererAsset2D : AcaciaRendererAsset
{
    [SerializeField]
    [Group("Renderer")]
    [InspectorName("Isometric Angle")]
    [InspectorOrder(0)]
    [Range(0.0f, 90.0f)]
    internal float isometric_angle = 45.0f;

    public float IsometricAngle
    {
        get => isometric_angle;
        set => isometric_angle = value;
    }

    protected override string RendererAssetTypeName => nameof(AcaciaRendererAsset2D);
    protected override bool IsRenderer2D => true;
    protected override IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds => new[]
    {
        AcaciaRenderFeatureIds.Sprites,
        AcaciaRenderFeatureIds.Composite,
    };

    protected override void ValidateRendererSettings(List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!float.IsFinite(isometric_angle) || isometric_angle < 0.0f || isometric_angle > 90.0f)
        {
            diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP110",
                $"Renderer isometric_angle must be finite and within [0, 90] degrees; got {isometric_angle}."));
        }
    }

    protected override void AddRendererSpecificConfig(Dictionary<string, object> config)
    {
        config["isometric_angle"] = isometric_angle;
    }

    internal static byte[] CreateDefaultConfigPayload(bool includeUi = true)
    {
        var renderer = new AcaciaRendererAsset2D();
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = nameof(AcaciaRendererAsset2D),
            ["isometric_angle"] = renderer.isometric_angle,
        };
        var features = new List<object>();
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Sprites);
        if (includeUi)
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UiWorldSpace);
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Composite);
        if (includeUi)
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UiOverlay);
        config["features"] = features;
        return BinaryValueWriter.EncodeTable(config);
    }
}

/// <summary>
/// Draws the 2D scene in sort order: sprites and tilemaps in one
/// painter-ordered pass, which the 2D lights then light.
/// </summary>
public sealed class AcaciaSpritesFeature : AcaciaRendererFeatureAsset2D
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Sprites;
    public override string DisplayName => "Sprites";
}

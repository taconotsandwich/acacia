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
        AcaciaRenderFeatureIds.Render2D,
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
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Render2D);
        if (includeUi)
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UiWorldSpace);
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Composite);
        if (includeUi)
            AddDefaultFeature(features, AcaciaRenderFeatureIdValues.UiOverlay);
        config["features"] = features;
        return BinaryValueWriter.EncodeTable(config);
    }
}

public sealed class AcaciaRenderFeature2D : AcaciaRendererFeatureAsset2D
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Render2D;
    public override string DisplayName => "2D Renderer";
}

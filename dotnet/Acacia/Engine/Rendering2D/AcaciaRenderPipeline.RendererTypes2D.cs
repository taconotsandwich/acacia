#nullable enable
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering2D;

public sealed class AcaciaRendererAsset2D : AcaciaRendererAsset
{
    protected override string RendererAssetTypeName => nameof(AcaciaRendererAsset2D);
    protected override bool IsRenderer2D => true;
    protected override IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds => new[]
    {
        AcaciaRenderFeatureIds.Render2D,
        AcaciaRenderFeatureIds.Composite,
    };

    internal static byte[] CreateDefaultConfigPayload(bool includeUi = true)
    {
        var renderer = new AcaciaRendererAsset2D();
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = nameof(AcaciaRendererAsset2D),
            ["render_target"] = renderer.RenderTargetSettings(),
        };
        var features = new List<object>();
        AddDefaultFeature(features, AcaciaRenderFeatureIdValues.Render2D);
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

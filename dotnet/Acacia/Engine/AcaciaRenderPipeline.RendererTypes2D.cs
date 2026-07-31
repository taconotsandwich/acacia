#nullable enable
namespace Acacia.Engine;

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

    internal static byte[] CreateDefaultConfigPayload(bool includeUi = true)
    {
        var renderer = new AcaciaRenderer2DAsset();
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = nameof(AcaciaRenderer2DAsset),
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

public sealed class AcaciaRender2DFeature : AcaciaRenderer2DFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Render2D;
    public override string DisplayName => "2D Renderer";
}

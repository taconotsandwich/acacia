#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaIndirectDrawFeatureAsset : AcaciaRendererFeature3DAsset
{
    [SerializeField]
    [Group("Indirect Draw")]
    [InspectorName("Max Draws")]
    [InspectorOrder(10)]
    internal int max_draws = 100000;
    [SerializeField]
    [InspectorName("Compact Draws")]
    [InspectorOrder(11)]
    [EndGroup]
    internal bool compact_draws = true;

    public int MaxDraws { get => max_draws; set => max_draws = value; }
    public bool CompactDraws { get => compact_draws; set => compact_draws = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.IndirectDraw;
    public override string DisplayName => "Indirect Draw";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_draws), MaxDraws),
            Setting(nameof(compact_draws), CompactDraws),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxDraws < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_draws), "must be at least 1.");
    }
}

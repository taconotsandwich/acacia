#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.indirectdrawfeature")]
public sealed class AcaciaIndirectDrawFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("Indirect Draw")]
    [InspectorName("Max Draws")]
    [InspectorOrder(10)]
    private int _maxDraws = 100000;

    [SerializeField]
    [InspectorName("Compact Draws")]
    [InspectorOrder(11)]
    [EndGroup]
    private bool _compactDraws = true;

    public int MaxDraws
    {
        get => _maxDraws;
        set => _maxDraws = value;
    }
    public bool CompactDraws
    {
        get => _compactDraws;
        set => _compactDraws = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.IndirectDraw;
    public override string DisplayName => "Indirect Draw";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[] { Setting(nameof(_maxDraws), MaxDraws), Setting(nameof(_compactDraws), CompactDraws) };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxDraws < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxDraws), "must be at least 1.");
    }
}

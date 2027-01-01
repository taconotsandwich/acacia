#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[AssetCatalogType("acacia.render3d.hizbuildfeature")]
internal sealed class AcaciaHiZBuildFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("Hi-Z")]
    [InspectorName("Max Mip Levels")]
    [InspectorOrder(10)]
    [EndGroup]
    private int _maxMipLevels = 10;

    public int MaxMipLevels
    {
        get => _maxMipLevels;
        set => _maxMipLevels = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.HiZBuild;
    public override string DisplayName => "Hi-Z Build";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[] { Setting(nameof(_maxMipLevels), MaxMipLevels) };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxMipLevels < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxMipLevels), "must be at least 1.");
    }
}

#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

internal sealed class AcaciaHizFeatureAsset : AcaciaRendererFeature3DAsset
{
    [SerializeField]
    [Group("Hi-Z")]
    [InspectorName("Max Mip Levels")]
    [InspectorOrder(10)]
    [EndGroup]
    internal int max_mip_levels = 10;

    public int MaxMipLevels { get => max_mip_levels; set => max_mip_levels = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.HizBuild;
    public override string DisplayName => "Hi-Z Build";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_mip_levels), MaxMipLevels),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxMipLevels < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_mip_levels), "must be at least 1.");
    }
}

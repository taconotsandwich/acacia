#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.skyfeature")]
public sealed class AcaciaSkyFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("Atmosphere")]
    [InspectorName("Aerial Slices")]
    [InspectorOrder(10)]
    [Range(1.0f, 128.0f)]
    [EndGroup]
    private int _aerialSlices = 32;

    [SerializeField]
    [Group("Environment")]
    [InspectorName("Update")]
    [InspectorOrder(20)]
    [EndGroup]
    private SkyEnvironmentUpdate _environmentUpdate = SkyEnvironmentUpdate.OnChange;

    [SerializeField]
    [Group("Clouds")]
    [InspectorName("Quality")]
    [InspectorOrder(30)]
    [EndGroup]
    private CloudQuality _cloudsQuality = CloudQuality.Reference;

    public int AerialSlices
    {
        get => _aerialSlices;
        set
        {
            if (value < 1 || value > 128)
                throw new ArgumentOutOfRangeException(nameof(value));
            _aerialSlices = value;
        }
    }

    public SkyEnvironmentUpdate EnvironmentUpdate
    {
        get => _environmentUpdate;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _environmentUpdate = value;
        }
    }

    public CloudQuality CloudsQuality
    {
        get => _cloudsQuality;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _cloudsQuality = value;
        }
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Sky;
    public override string DisplayName => "Sky";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_aerialSlices), AerialSlices),
            Setting(nameof(_environmentUpdate), (int)EnvironmentUpdate),
            Setting(nameof(_cloudsQuality), (int)CloudsQuality),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (AerialSlices < 1 || AerialSlices > 128)
            AddInvalidSetting(assetId, diagnostics, nameof(_aerialSlices), "must be between 1 and 128.");
    }
}

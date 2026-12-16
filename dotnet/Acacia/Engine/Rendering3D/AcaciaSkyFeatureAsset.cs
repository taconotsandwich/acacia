#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed class AcaciaSkyFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("Atmosphere")]
    [InspectorName("Aerial Slices")]
    [InspectorOrder(10)]
    [Range(1.0f, 128.0f)]
    [EndGroup]
    internal int aerial_slices = 32;

    [SerializeField]
    [Group("Environment")]
    [InspectorName("Update")]
    [InspectorOrder(20)]
    [EndGroup]
    internal SkyEnvironmentUpdate environment_update = SkyEnvironmentUpdate.OnChange;

    [SerializeField]
    [Group("Clouds")]
    [InspectorName("Quality")]
    [InspectorOrder(30)]
    [EndGroup]
    internal CloudQuality clouds_quality = CloudQuality.Reference;

    public int AerialSlices
    {
        get => aerial_slices;
        set
        {
            if (value < 1 || value > 128)
                throw new ArgumentOutOfRangeException(nameof(value));
            aerial_slices = value;
        }
    }

    public SkyEnvironmentUpdate EnvironmentUpdate
    {
        get => environment_update;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            environment_update = value;
        }
    }

    public CloudQuality CloudsQuality
    {
        get => clouds_quality;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            clouds_quality = value;
        }
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Sky;
    public override string DisplayName => "Sky";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(aerial_slices), AerialSlices),
            Setting(nameof(environment_update), (int)EnvironmentUpdate),
            Setting(nameof(clouds_quality), (int)CloudsQuality),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (AerialSlices < 1 || AerialSlices > 128)
            AddInvalidSetting(assetId, diagnostics, nameof(aerial_slices), "must be between 1 and 128.");
        if (!EnumGuards.IsDefined(EnvironmentUpdate))
            AddInvalidSetting(assetId, diagnostics, nameof(environment_update), "must be OnChange or EveryFrame.");
        if (!EnumGuards.IsDefined(CloudsQuality))
            AddInvalidSetting(assetId, diagnostics, nameof(clouds_quality), "must be Reference, Low, Medium, or High.");
    }
}

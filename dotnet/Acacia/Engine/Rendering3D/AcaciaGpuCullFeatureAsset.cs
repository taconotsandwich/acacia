#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

[AssetCatalogType("acacia.render3d.gpucullfeature")]
internal sealed class AcaciaGpuCullFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("GPU Culling")]
    [InspectorName("Max Instances")]
    [InspectorOrder(10)]
    private int _maxInstances = 100000;

    [SerializeField]
    [InspectorName("Occlusion Culling")]
    [InspectorOrder(11)]
    [EndGroup]
    private bool _occlusionCulling = true;

    public int MaxInstances
    {
        get => _maxInstances;
        set => _maxInstances = value;
    }
    public bool OcclusionCulling
    {
        get => _occlusionCulling;
        set => _occlusionCulling = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.GpuCull;
    public override string DisplayName => "GPU Culling";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[] { Setting(nameof(_maxInstances), MaxInstances), Setting(nameof(_occlusionCulling), OcclusionCulling) };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxInstances < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxInstances), "must be non-negative.");
    }
}

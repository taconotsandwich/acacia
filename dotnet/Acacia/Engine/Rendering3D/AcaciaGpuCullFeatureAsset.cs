#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

internal sealed class AcaciaGpuCullFeatureAsset : AcaciaRendererFeature3DAsset
{
    [SerializeField]
    [Group("GPU Culling")]
    [InspectorName("Max Instances")]
    [InspectorOrder(10)]
    internal int max_instances = 100000;
    [SerializeField]
    [InspectorName("Occlusion Culling")]
    [InspectorOrder(11)]
    [EndGroup]
    internal bool occlusion_culling = true;

    public int MaxInstances { get => max_instances; set => max_instances = value; }
    public bool OcclusionCulling { get => occlusion_culling; set => occlusion_culling = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.GpuCull;
    public override string DisplayName => "GPU Culling";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_instances), MaxInstances),
            Setting(nameof(occlusion_culling), OcclusionCulling),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxInstances < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(max_instances), "must be non-negative.");
    }
}

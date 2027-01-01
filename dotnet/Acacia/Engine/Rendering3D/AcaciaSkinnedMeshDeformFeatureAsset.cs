#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Skinned mesh draw path control. Disabled by default because skinned meshes render through the normal mesh passes.
/// </summary>
[AssetCatalogType("acacia.render3d.skinnedmeshdeformfeature")]
internal sealed class AcaciaSkinnedMeshDeformFeatureAsset : AcaciaRenderFeature3DAsset
{
    public AcaciaSkinnedMeshDeformFeatureAsset()
    {
        Enabled = false;
    }

    [SerializeField]
    [Group("Skinning")]
    [InspectorName("Max Bones Per Mesh")]
    [InspectorOrder(10)]
    private int _maxBonesPerMesh = 256;

    [SerializeField]
    [InspectorName("GPU Skinning")]
    [InspectorOrder(11)]
    [EndGroup]
    private bool _gpuSkinning = true;

    public int MaxBonesPerMesh
    {
        get => _maxBonesPerMesh;
        set => _maxBonesPerMesh = value;
    }
    public bool GpuSkinning
    {
        get => _gpuSkinning;
        set => _gpuSkinning = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.SkinnedMeshDeform;
    public override string DisplayName => "Skinned Mesh Deformation";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[] { Setting(nameof(_maxBonesPerMesh), MaxBonesPerMesh), Setting(nameof(_gpuSkinning), GpuSkinning) };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxBonesPerMesh < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxBonesPerMesh), "must be at least 1.");
    }
}

#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Skinned mesh draw path control. Disabled by default because skinned meshes render through the normal mesh passes.
/// </summary>
internal sealed class AcaciaSkinnedMeshDeformFeatureAsset : AcaciaRenderFeature3DAsset
{
    public AcaciaSkinnedMeshDeformFeatureAsset()
    {
        enabled = false;
    }

    [SerializeField]
    [Group("Skinning")]
    [InspectorName("Max Bones Per Mesh")]
    [InspectorOrder(10)]
    internal int max_bones_per_mesh = 256;

    [SerializeField]
    [InspectorName("GPU Skinning")]
    [InspectorOrder(11)]
    [EndGroup]
    internal bool gpu_skinning = true;

    public int MaxBonesPerMesh
    {
        get => max_bones_per_mesh;
        set => max_bones_per_mesh = value;
    }
    public bool GpuSkinning
    {
        get => gpu_skinning;
        set => gpu_skinning = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.SkinnedMeshDeform;
    public override string DisplayName => "Skinned Mesh Deformation";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[] { Setting(nameof(max_bones_per_mesh), MaxBonesPerMesh), Setting(nameof(gpu_skinning), GpuSkinning) };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxBonesPerMesh < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_bones_per_mesh), "must be at least 1.");
    }
}

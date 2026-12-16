#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>Renderer quality for the scene's VolumetricFog component.</summary>
public sealed class AcaciaVolumetricFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField, InspectorName("Grid Width"), InspectorOrder(10), Range(1f, 256f)]
    internal int grid_width = 160;

    [SerializeField, InspectorName("Grid Height"), InspectorOrder(11), Range(1f, 256f)]
    internal int grid_height = 90;

    [SerializeField, InspectorName("Depth Slices"), InspectorOrder(12), Range(1f, 256f)]
    internal int depth_slices = 64;

    public int GridWidth
    {
        get => grid_width;
        set => grid_width = value;
    }
    public int GridHeight
    {
        get => grid_height;
        set => grid_height = value;
    }
    public int DepthSlices
    {
        get => depth_slices;
        set => depth_slices = value;
    }
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Volumetric;
    public override string DisplayName => "Volumetric Fog";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(grid_width), GridWidth),
            Setting(nameof(grid_height), GridHeight),
            Setting(nameof(depth_slices), DepthSlices),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (GridWidth < 1 || GridWidth > 256)
            AddInvalidSetting(assetId, diagnostics, nameof(grid_width), "must be between 1 and 256.");
        if (GridHeight < 1 || GridHeight > 256)
            AddInvalidSetting(assetId, diagnostics, nameof(grid_height), "must be between 1 and 256.");
        if (DepthSlices < 1 || DepthSlices > 256)
            AddInvalidSetting(assetId, diagnostics, nameof(depth_slices), "must be between 1 and 256.");
    }
}

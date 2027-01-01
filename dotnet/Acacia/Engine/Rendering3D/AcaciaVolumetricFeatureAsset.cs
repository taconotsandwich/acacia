#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>Renderer quality for the scene's VolumetricFog component.</summary>
[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.volumetricfeature")]
public sealed class AcaciaVolumetricFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField, InspectorName("Grid Width"), InspectorOrder(10), Range(1f, 256f)]
    private int _gridWidth = 160;

    [SerializeField, InspectorName("Grid Height"), InspectorOrder(11), Range(1f, 256f)]
    private int _gridHeight = 90;

    [SerializeField, InspectorName("Depth Slices"), InspectorOrder(12), Range(1f, 256f)]
    private int _depthSlices = 64;

    public int GridWidth
    {
        get => _gridWidth;
        set => _gridWidth = value;
    }
    public int GridHeight
    {
        get => _gridHeight;
        set => _gridHeight = value;
    }
    public int DepthSlices
    {
        get => _depthSlices;
        set => _depthSlices = value;
    }
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Volumetric;
    public override string DisplayName => "Volumetric Fog";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(_gridWidth), GridWidth),
            Setting(nameof(_gridHeight), GridHeight),
            Setting(nameof(_depthSlices), DepthSlices),
        };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (GridWidth < 1 || GridWidth > 256)
            AddInvalidSetting(assetId, diagnostics, nameof(_gridWidth), "must be between 1 and 256.");
        if (GridHeight < 1 || GridHeight > 256)
            AddInvalidSetting(assetId, diagnostics, nameof(_gridHeight), "must be between 1 and 256.");
        if (DepthSlices < 1 || DepthSlices > 256)
            AddInvalidSetting(assetId, diagnostics, nameof(_depthSlices), "must be between 1 and 256.");
    }
}

#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Blurs what lies off the plane a camera's lens focuses on, for cameras enabling
/// <c>acacia::depth_of_field</c> via <see cref="CameraRenderOverrides"/> or an active zone override.
/// </summary>
[NoRustTwin("Authoring 3D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render3d.depthoffieldfeature")]
public sealed class AcaciaDepthOfFieldFeatureAsset : AcaciaRenderFeature3DAsset
{
    [SerializeField]
    [Group("Depth of Field")]
    [InspectorName("Max Blur Radius")]
    [InspectorOrder(10)]
    [Range(0.0f, 0.1f)]
    [EndGroup]
    private float _maxBlurRadius = 0.015f;

    /// <summary>
    /// The largest blur drawn, as a radius over the view height. A lens that would blur
    /// more is held to this. Between 0 and 0.1.
    /// </summary>
    public float MaxBlurRadius
    {
        get => _maxBlurRadius;
        set => _maxBlurRadius = value;
    }

    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DepthOfField;
    public override string DisplayName => "Depth of Field";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[] { Setting(nameof(_maxBlurRadius), MaxBlurRadius) };

    internal override void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(MaxBlurRadius) || MaxBlurRadius < 0.0f || MaxBlurRadius > 0.1f)
            AddInvalidSetting(assetId, diagnostics, nameof(_maxBlurRadius), "must be finite and between 0 and 0.1.");
    }
}

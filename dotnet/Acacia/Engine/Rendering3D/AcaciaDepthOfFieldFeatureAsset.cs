#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Blurs what lies off the plane a camera's lens focuses on, for the cameras whose
/// <see cref="Cameras3D.Camera3D.Effects"/> name <see cref="Cameras3D.CameraEffects.DepthOfField"/>.
/// </summary>
public sealed class AcaciaDepthOfFieldFeatureAsset : AcaciaRendererFeature3DAsset
{
    [SerializeField]
    [Group("Depth of Field")]
    [InspectorName("Max Blur Radius")]
    [InspectorOrder(10)]
    [Range(0.0f, 0.1f)]
    [EndGroup]
    internal float max_blur_radius = 0.015f;

    /// <summary>
    /// The largest blur drawn, as a radius over the view height. A lens that would blur
    /// more is held to this. Between 0 and 0.1.
    /// </summary>
    public float MaxBlurRadius { get => max_blur_radius; set => max_blur_radius = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.DepthOfField;
    public override string DisplayName => "Depth of Field";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_blur_radius), MaxBlurRadius),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(MaxBlurRadius) || MaxBlurRadius < 0.0f || MaxBlurRadius > 0.1f)
            AddInvalidSetting(assetId, diagnostics, nameof(max_blur_radius), "must be finite and between 0 and 0.1.");
    }
}

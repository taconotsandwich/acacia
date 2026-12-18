#nullable enable
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Rendering;

/// <summary>Stable IDs for Acacia's built-in render pipeline features.</summary>
internal static class AcaciaRenderFeatureIds
{
    public static AcaciaRenderFeatureId Shadow { get; } = new(AcaciaRenderFeatureIdValues.Shadow);
    public static AcaciaRenderFeatureId Opaque { get; } = new(AcaciaRenderFeatureIdValues.Opaque);
    public static AcaciaRenderFeatureId Transparent { get; } = new(AcaciaRenderFeatureIdValues.Transparent);
    public static AcaciaRenderFeatureId LightClusters { get; } = new(AcaciaRenderFeatureIdValues.LightClusters);
    public static AcaciaRenderFeatureId GBuffer { get; } = new(AcaciaRenderFeatureIdValues.GBuffer);
    public static AcaciaRenderFeatureId DepthCopy { get; } = new(AcaciaRenderFeatureIdValues.DepthCopy);
    public static AcaciaRenderFeatureId Decal { get; } = new(AcaciaRenderFeatureIdValues.Decal);
    public static AcaciaRenderFeatureId Volumetric { get; } = new(AcaciaRenderFeatureIdValues.Volumetric);
    public static AcaciaRenderFeatureId Ssao { get; } = new(AcaciaRenderFeatureIdValues.Ssao);
    public static AcaciaRenderFeatureId ContactShadow { get; } = new(AcaciaRenderFeatureIdValues.ContactShadow);
    public static AcaciaRenderFeatureId DeferredLighting { get; } = new(AcaciaRenderFeatureIdValues.DeferredLighting);
    public static AcaciaRenderFeatureId Subsurface { get; } = new(AcaciaRenderFeatureIdValues.Subsurface);
    public static AcaciaRenderFeatureId Sky { get; } = new(AcaciaRenderFeatureIdValues.Sky);
    internal static AcaciaRenderFeatureId HiZBuild { get; } = new(AcaciaRenderFeatureIdValues.HiZBuild);
    internal static AcaciaRenderFeatureId Ssr { get; } = new(AcaciaRenderFeatureIdValues.Ssr);
    public static AcaciaRenderFeatureId DepthOfField { get; } = new(AcaciaRenderFeatureIdValues.DepthOfField);
    public static AcaciaRenderFeatureId MotionBlur { get; } = new(AcaciaRenderFeatureIdValues.MotionBlur);
    public static AcaciaRenderFeatureId TemporalAntiAliasing { get; } =
        new(AcaciaRenderFeatureIdValues.TemporalAntiAliasing);
    public static AcaciaRenderFeatureId Bloom { get; } = new(AcaciaRenderFeatureIdValues.Bloom);
    public static AcaciaRenderFeatureId ColorGrading { get; } = new(AcaciaRenderFeatureIdValues.ColorGrading);
    public static AcaciaRenderFeatureId AntiAliasing { get; } = new(AcaciaRenderFeatureIdValues.AntiAliasing);
    public static AcaciaRenderFeatureId Tonemap { get; } = new(AcaciaRenderFeatureIdValues.Tonemap);
    public static AcaciaRenderFeatureId Sprites { get; } = new(AcaciaRenderFeatureIdValues.Sprites);
    public static AcaciaRenderFeatureId WorldSprites { get; } = new(AcaciaRenderFeatureIdValues.WorldSprites);
    public static AcaciaRenderFeatureId UIOverlay { get; } = new(AcaciaRenderFeatureIdValues.UIOverlay);
    public static AcaciaRenderFeatureId UIScreenCamera { get; } = new(AcaciaRenderFeatureIdValues.UIScreenCamera);
    public static AcaciaRenderFeatureId UIWorldSpace { get; } = new(AcaciaRenderFeatureIdValues.UIWorldSpace);
    public static AcaciaRenderFeatureId Composite { get; } = new(AcaciaRenderFeatureIdValues.Composite);
    internal static AcaciaRenderFeatureId GpuCull { get; } = new(AcaciaRenderFeatureIdValues.GpuCull);
    public static AcaciaRenderFeatureId IndirectDraw { get; } = new(AcaciaRenderFeatureIdValues.IndirectDraw);
    internal static AcaciaRenderFeatureId SkinnedMeshDeform { get; } =
        new(AcaciaRenderFeatureIdValues.SkinnedMeshDeform);
}

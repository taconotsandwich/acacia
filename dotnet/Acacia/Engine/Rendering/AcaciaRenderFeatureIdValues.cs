#nullable enable
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Rendering;

internal static class AcaciaRenderFeatureIdValues
{
    internal const string Shadow = "acacia::shadow";
    internal const string Opaque = "acacia::opaque";
    internal const string Transparent = "acacia::transparent";
    internal const string LightClusters = "acacia::light_clusters";
    internal const string GBuffer = "acacia::gbuffer";
    internal const string DepthCopy = "acacia::depth_copy";
    internal const string Decal = "acacia::decal";
    internal const string Volumetric = "acacia::volumetric";
    internal const string Ssao = "acacia::ssao";
    internal const string ContactShadow = "acacia::contact_shadow";
    internal const string DeferredLighting = "acacia::deferred_lighting";
    internal const string Subsurface = "acacia::subsurface";
    internal const string Sky = "acacia::sky";
    internal const string HiZBuild = "acacia::hiz_build";
    internal const string Ssr = "acacia::ssr";
    internal const string DepthOfField = "acacia::depth_of_field";
    internal const string MotionBlur = "acacia::motion_blur";
    internal const string TemporalAntiAliasing = "acacia::temporal_anti_aliasing";
    internal const string Bloom = "acacia::bloom";
    internal const string ColorGrading = "acacia::color_grading";
    internal const string AntiAliasing = "acacia::anti_aliasing";
    internal const string Tonemap = "acacia::tonemap";
    internal const string Sprites = "acacia::sprites";
    internal const string WorldSprites = "acacia::world_sprites";
    internal const string UIOverlay = "acacia::ui_overlay";
    internal const string UIScreenCamera = "acacia::ui_screen_camera";
    internal const string UIWorldSpace = "acacia::ui_world_space";
    internal const string Composite = "acacia::composite";
    internal const string GpuCull = "acacia::gpu_cull";
    internal const string IndirectDraw = "acacia::indirect_draw";
    internal const string SkinnedMeshDeform = "acacia::skinned_mesh_deform";
}

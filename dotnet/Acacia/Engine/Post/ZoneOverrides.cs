using Acacia.Engine.Audio;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Post;

public static class ZoneOverrides
{
    public static void Register()
    {
        using var bloomOverride = ZoneOverrideRegistry.Register<BloomOverride>();
        using var colorGradingOverride = ZoneOverrideRegistry.Register<ColorGradingOverride>();
        using var tonemapOverride = ZoneOverrideRegistry.Register<TonemapOverride>();
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
        using var depthOfFieldOverride = ZoneOverrideRegistry.Register<DepthOfFieldOverride>();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
        using var motionBlurOverride = ZoneOverrideRegistry.Register<MotionBlurOverride>();
#endif
    }
}

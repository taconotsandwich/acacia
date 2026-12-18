using Acacia.Engine.Audio;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Rendering3D;

public static class ZoneOverrides
{
    public static void Register()
    {
        using var contactShadowOverride = ZoneOverrideRegistry.Register<ContactShadowOverride>();
        using var exposureOverride = ZoneOverrideRegistry.Register<ExposureOverride>();
    }
}

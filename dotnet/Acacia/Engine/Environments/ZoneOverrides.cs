using Acacia.Engine.Audio;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Environments;

public static class ZoneOverrides
{
    public static void Register()
    {
        using var atmosphereOverride = ZoneOverrideRegistry.Register<AtmosphereOverride>();
        using var cloudCoverageOverride = ZoneOverrideRegistry.Register<CloudCoverageOverride>();
    }
}

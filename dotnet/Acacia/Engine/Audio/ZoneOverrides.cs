using Acacia.Engine.Zones;

namespace Acacia.Engine.Audio;

/// <summary>Registers audio zone override bindings against the active registry.</summary>
public static class ZoneOverrides
{
    public static void Register()
    {
        using var reverbSend = ZoneOverrideRegistry.Register<AudioReverbSend>();
    }
}

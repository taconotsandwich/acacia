namespace Acacia.Engine.Zones;

public static partial class Zones
{
    public static void Install() => ZoneNative.Check(NativeMethods.acacia_zone_install());
}

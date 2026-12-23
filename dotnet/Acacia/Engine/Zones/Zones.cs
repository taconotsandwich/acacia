#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

public static partial class Zones
{
    internal static void Prepare() => ZoneNative.Check(NativeMethods.acacia_zone_prepare());

    internal static ZoneSnapshot2D Snapshot2D() => ZoneSnapshot2D.Acquire();

    internal static ZoneSnapshot3D Snapshot3D() => ZoneSnapshot3D.Acquire();

    public static ZoneQuery2D Query2D(Vector2 point, ZoneLayerMask layers)
    {
        using var snapshot = Snapshot2D();
        return snapshot.Query(point, layers);
    }

    public static ZoneQuery3D Query3D(Vector3 point, ZoneLayerMask layers)
    {
        using var snapshot = Snapshot3D();
        return snapshot.Query(point, layers);
    }

    public static T Evaluate2D<T>(Vector2 point, ZoneLayerMask layers, ZoneType<T> type, T @base)
    {
        using var query = Query2D(point, layers);
        return query.Resolve(type, @base);
    }

    public static T Evaluate3D<T>(Vector3 point, ZoneLayerMask layers, ZoneType<T> type, T @base)
    {
        using var query = Query3D(point, layers);
        return query.Resolve(type, @base);
    }

    internal static void Install() => ZoneNative.Check(NativeMethods.acacia_zone_install());
}

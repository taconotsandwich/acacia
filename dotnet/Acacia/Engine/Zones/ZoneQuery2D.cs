#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

/// <summary>The 2D zones that cover one point.</summary>
public sealed class ZoneQuery2D : ZoneQuery
{
    private readonly FfiZoneQuery2DInfo _info;

    internal unsafe ZoneQuery2D(ulong handle, ZoneQueryBuffer? leasedBuffer)
        : base(handle, leasedBuffer)
    {
        FfiZoneQuery2DInfo info = default;
        try
        {
            ZoneNative.Check(NativeMethods.acacia_zone_query2d_info(handle, (IntPtr)(&info)));
        }
        catch
        {
            Dispose();
            throw;
        }
        _info = info;
    }

    internal static ZoneQuery2D FromNativeHandle(ulong handle) => new(handle, null);

    public Vector2 Point
    {
        get
        {
            RequireLive();
            return new Vector2(_info.Point.X, _info.Point.Y);
        }
    }

    private protected override ulong QueriedRevision => _info.SnapshotRevision;

    private protected override ZoneLayerMask QueriedLayers => new(_info.Layers);

    private protected override ZoneQueryWire.HitsCall HitsCall => NativeMethods.acacia_zone_query2d_hits;

    private protected override ZoneQueryWire.ContributionsCall ContributionsCall =>
        NativeMethods.acacia_zone_query2d_contributions;

    private protected override ZoneQueryWire.ResolveCall ResolveCall => NativeMethods.acacia_zone_query2d_resolve;

    private protected override StatusCode Release(ulong handle) => NativeMethods.acacia_zone_query2d_release(handle);
}

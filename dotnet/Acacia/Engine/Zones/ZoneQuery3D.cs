#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

/// <summary>The 3D zones that cover one point.</summary>
public sealed class ZoneQuery3D : ZoneQuery
{
    private readonly FfiZoneQuery3DInfo _info;

    internal unsafe ZoneQuery3D(ulong handle, ZoneQueryBuffer? leasedBuffer)
        : base(handle, leasedBuffer)
    {
        FfiZoneQuery3DInfo info = default;
        try
        {
            ZoneNative.Check(NativeMethods.acacia_zone_query3d_info(handle, (IntPtr)(&info)));
        }
        catch
        {
            Dispose();
            throw;
        }
        _info = info;
    }

    internal static ZoneQuery3D FromNativeHandle(ulong handle) => new(handle, null);

    public Vector3 Point
    {
        get
        {
            RequireLive();
            return new Vector3(_info.Point.X, _info.Point.Y, _info.Point.Z);
        }
    }

    private protected override ulong QueriedRevision => _info.SnapshotRevision;

    private protected override ZoneLayerMask QueriedLayers => new(_info.Layers);

    private protected override ZoneQueryWire.HitsCall HitsCall => NativeMethods.acacia_zone_query3d_hits;

    private protected override ZoneQueryWire.ContributionsCall ContributionsCall =>
        NativeMethods.acacia_zone_query3d_contributions;

    private protected override ZoneQueryWire.ResolveCall ResolveCall => NativeMethods.acacia_zone_query3d_resolve;

    private protected override StatusCode Release(ulong handle) => NativeMethods.acacia_zone_query3d_release(handle);
}

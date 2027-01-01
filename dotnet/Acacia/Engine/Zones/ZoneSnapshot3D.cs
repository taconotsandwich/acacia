#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

internal sealed class ZoneSnapshot3D : IDisposable
{
    private ulong _handle;
    private bool _disposed;
    private readonly ulong _revision;
    private readonly int _zoneCount;

    private unsafe ZoneSnapshot3D(ulong handle)
    {
        _handle = handle;
        try
        {
            FfiZoneSnapshotInfo info = default;
            ZoneNative.Check(NativeMethods.acacia_zone_snapshot3d_info(handle, (IntPtr)(&info)));
            _revision = info.Revision;
            _zoneCount = checked((int)info.ZoneCount);
        }
        catch
        {
            _handle = 0;
            _disposed = true;
            NativeMethods.acacia_zone_snapshot3d_release(handle);
            throw;
        }
    }

    internal static unsafe ZoneSnapshot3D Acquire()
    {
        ulong handle = 0;
        ZoneNative.Check(NativeMethods.acacia_zone_snapshot3d_acquire((IntPtr)(&handle)));
        return new ZoneSnapshot3D(handle);
    }

    public ulong Revision
    {
        get
        {
            RequireLive();
            return _revision;
        }
    }

    public int ZoneCount
    {
        get
        {
            RequireLive();
            return _zoneCount;
        }
    }

    public unsafe ZoneQuery3D Query(Vector3 point, ZoneLayerMask layers)
    {
        RequireLive();
        ulong handle = 0;
        ZoneNative.Check(
            NativeMethods.acacia_zone_snapshot3d_query(
                _handle,
                new Vec3
                {
                    X = point.X,
                    Y = point.Y,
                    Z = point.Z,
                },
                layers.Value,
                (IntPtr)(&handle)
            )
        );
        return new ZoneQuery3D(handle, null);
    }

    public unsafe ZoneQuery3D QueryInto(Vector3 point, ZoneLayerMask layers, ZoneQueryBuffer buffer)
    {
        ArgumentNullException.ThrowIfNull(buffer);
        RequireLive();
        ulong bufHandle = buffer.BeginLease();
        ulong handle = 0;
        try
        {
            ZoneNative.Check(
                NativeMethods.acacia_zone_snapshot3d_query_into(
                    _handle,
                    new Vec3
                    {
                        X = point.X,
                        Y = point.Y,
                        Z = point.Z,
                    },
                    layers.Value,
                    bufHandle,
                    (IntPtr)(&handle)
                )
            );
        }
        catch
        {
            buffer.AbortLease();
            throw;
        }
        return new ZoneQuery3D(handle, buffer);
    }

    private void RequireLive()
    {
        if (_disposed || _handle == 0)
            throw new ZoneException(ZoneErrorCode.StaleHandle, "3D zone snapshot handle was disposed.");
    }

    public void Dispose()
    {
        if (_disposed)
            return;
        _disposed = true;
        ulong handle = _handle;
        _handle = 0;
        if (handle != 0)
            ZoneNative.Check(NativeMethods.acacia_zone_snapshot3d_release(handle));
    }
}

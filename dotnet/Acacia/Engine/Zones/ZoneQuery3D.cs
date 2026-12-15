#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

public sealed class ZoneQuery3D : IDisposable
{
    private ulong _handle;
    private bool _disposed;
    private readonly ZoneQueryBuffer? _leasedBuffer;
    private readonly FfiZoneQuery3DInfo _info;

    internal unsafe ZoneQuery3D(ulong handle, ZoneQueryBuffer? leasedBuffer)
    {
        _handle = handle;
        _leasedBuffer = leasedBuffer;
        try
        {
            FfiZoneQuery3DInfo info = default;
            ZoneNative.Check(NativeMethods.acacia_zone_query3d_info(handle, (IntPtr)(&info)));
            _info = info;
        }
        catch
        {
            _handle = 0;
            _disposed = true;
            try
            {
                NativeMethods.acacia_zone_query3d_release(handle);
            }
            finally
            {
                _leasedBuffer?.EndLease();
            }
            throw;
        }
    }

    internal static ZoneQuery3D FromNativeHandle(ulong handle) => new(handle, null);

    public ulong SnapshotRevision
    {
        get
        {
            RequireLive();
            return _info.SnapshotRevision;
        }
    }

    public Vector3 Point
    {
        get
        {
            RequireLive();
            return new Vector3(_info.Point.X, _info.Point.Y, _info.Point.Z);
        }
    }

    public ZoneLayerMask Layers
    {
        get
        {
            RequireLive();
            return new ZoneLayerMask(_info.Layers);
        }
    }

    public IReadOnlyList<ZoneContribution<T>> Contributions<T>(ZoneType<T> type, Func<T, bool>? eligibility = null)
    {
        RequireLive();
        return ZoneQueryWire.Contributions(_handle, type, eligibility, NativeMethods.acacia_zone_query3d_contributions);
    }

    public T Resolve<T>(ZoneType<T> type, T @base, Func<T, bool>? eligibility = null)
    {
        RequireLive();
        return ZoneQueryWire.Resolve(
            _handle,
            type,
            @base,
            eligibility,
            NativeMethods.acacia_zone_query3d_contributions,
            NativeMethods.acacia_zone_query3d_resolve
        );
    }

    internal void RequireLive()
    {
        if (_disposed || _handle == 0)
            throw new ZoneError(ZoneErrorCode.StaleHandle, "3D zone query handle was disposed.");
    }

    public void Dispose()
    {
        if (_disposed)
            return;
        _disposed = true;
        ulong handle = _handle;
        _handle = 0;
        try
        {
            if (handle != 0)
                ZoneNative.Check(NativeMethods.acacia_zone_query3d_release(handle));
        }
        finally
        {
            _leasedBuffer?.EndLease();
        }
    }
}

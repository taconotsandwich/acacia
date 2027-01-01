#nullable enable

namespace Acacia.Engine.Zones;

internal sealed class ZoneQueryBuffer : IDisposable
{
    private ulong _handle;
    private bool _disposed;
    private bool _leased;

    public unsafe ZoneQueryBuffer(int capacity = 0)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(capacity);
        ulong handle = 0;
        ZoneNative.Check(NativeMethods.acacia_zone_query_buffer_create(checked((uint)capacity), (IntPtr)(&handle)));
        _handle = handle;
    }

    public int Capacity
    {
        get
        {
            RequireLive();
            unsafe
            {
                uint capacity = 0;
                ZoneNative.Check(NativeMethods.acacia_zone_query_buffer_info(_handle, (IntPtr)(&capacity)));
                return checked((int)capacity);
            }
        }
    }

    public void Reserve(int capacity)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(capacity);
        RequireNotLeased("reserve");
        ZoneNative.Check(NativeMethods.acacia_zone_query_buffer_reserve(_handle, checked((uint)capacity)));
    }

    internal ulong BeginLease()
    {
        RequireNotLeased("reuse");
        _leased = true;
        return _handle;
    }

    internal void AbortLease() => _leased = false;

    internal void EndLease() => _leased = false;

    private void RequireLive()
    {
        if (_disposed || _handle == 0)
            throw new ZoneException(ZoneErrorCode.StaleHandle, "Zone query buffer handle was disposed.");
    }

    private void RequireNotLeased(string action)
    {
        RequireLive();
        if (_leased)
        {
            throw new ZoneException(
                ZoneErrorCode.InvalidValue,
                $"Cannot {action} a ZoneQueryBuffer while a ZoneQuery leases it."
            );
        }
    }

    public void Dispose()
    {
        if (_disposed)
            return;
        if (_leased)
        {
            throw new ZoneException(
                ZoneErrorCode.InvalidValue,
                "Cannot dispose a ZoneQueryBuffer while a ZoneQuery leases it."
            );
        }
        _disposed = true;
        ulong handle = _handle;
        _handle = 0;
        if (handle != 0)
            ZoneNative.Check(NativeMethods.acacia_zone_query_buffer_release(handle));
    }
}

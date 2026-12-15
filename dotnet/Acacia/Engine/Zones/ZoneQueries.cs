#nullable enable

using System.Buffers.Binary;
using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Zones;

public enum ZoneDimension
{
    TwoD,
    ThreeD,
}

public sealed record ZoneContribution<T>(
    EntityRef Source,
    AssetRef<ZoneProfileAsset> Profile,
    int Priority,
    bool IsGlobal,
    float Factor,
    double ResolvedWeight,
    T Value);

public sealed class ZoneQueryBuffer : IDisposable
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
            throw new ZoneError(ZoneErrorCode.StaleHandle, "Zone query buffer handle was disposed.");
    }

    private void RequireNotLeased(string action)
    {
        RequireLive();
        if (_leased)
        {
            throw new ZoneError(
                ZoneErrorCode.InvalidValue,
                $"Cannot {action} a ZoneQueryBuffer while a ZoneQuery leases it.");
        }
    }

    public void Dispose()
    {
        if (_disposed) return;
        if (_leased)
        {
            throw new ZoneError(
                ZoneErrorCode.InvalidValue,
                "Cannot dispose a ZoneQueryBuffer while a ZoneQuery leases it.");
        }
        _disposed = true;
        ulong handle = _handle;
        _handle = 0;
        if (handle != 0)
            ZoneNative.Check(NativeMethods.acacia_zone_query_buffer_release(handle));
    }
}

public sealed class ZoneSnapshot2D : IDisposable
{
    private ulong _handle;
    private bool _disposed;
    private readonly ulong _revision;
    private readonly int _zoneCount;

    private unsafe ZoneSnapshot2D(ulong handle)
    {
        _handle = handle;
        try
        {
            FfiZoneSnapshotInfo info = default;
            ZoneNative.Check(NativeMethods.acacia_zone_snapshot2d_info(handle, (IntPtr)(&info)));
            _revision = info.Revision;
            _zoneCount = checked((int)info.ZoneCount);
        }
        catch
        {
            _handle = 0;
            _disposed = true;
            NativeMethods.acacia_zone_snapshot2d_release(handle);
            throw;
        }
    }

    internal static unsafe ZoneSnapshot2D Acquire()
    {
        ulong handle = 0;
        ZoneNative.Check(NativeMethods.acacia_zone_snapshot2d_acquire((IntPtr)(&handle)));
        return new ZoneSnapshot2D(handle);
    }

    public ulong Revision { get { RequireLive(); return _revision; } }

    public int ZoneCount { get { RequireLive(); return _zoneCount; } }

    public unsafe ZoneQuery2D Query(Vector2 point, ZoneLayerMask layers)
    {
        RequireLive();
        ulong handle = 0;
        ZoneNative.Check(NativeMethods.acacia_zone_snapshot2d_query(
            _handle,
            new Vec2 { X = point.X, Y = point.Y },
            layers.Value,
            (IntPtr)(&handle)));
        return new ZoneQuery2D(handle, null);
    }

    public unsafe ZoneQuery2D QueryInto(Vector2 point, ZoneLayerMask layers, ZoneQueryBuffer buffer)
    {
        ArgumentNullException.ThrowIfNull(buffer);
        RequireLive();
        ulong bufHandle = buffer.BeginLease();
        ulong handle = 0;
        try
        {
            ZoneNative.Check(NativeMethods.acacia_zone_snapshot2d_query_into(
                _handle,
                new Vec2 { X = point.X, Y = point.Y },
                layers.Value,
                bufHandle,
                (IntPtr)(&handle)));
        }
        catch
        {
            buffer.AbortLease();
            throw;
        }
        return new ZoneQuery2D(handle, buffer);
    }

    private void RequireLive()
    {
        if (_disposed || _handle == 0)
            throw new ZoneError(ZoneErrorCode.StaleHandle, "2D zone snapshot handle was disposed.");
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        ulong handle = _handle;
        _handle = 0;
        if (handle != 0)
            ZoneNative.Check(NativeMethods.acacia_zone_snapshot2d_release(handle));
    }
}

public sealed class ZoneSnapshot3D : IDisposable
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

    public ulong Revision { get { RequireLive(); return _revision; } }

    public int ZoneCount { get { RequireLive(); return _zoneCount; } }

    public unsafe ZoneQuery3D Query(Vector3 point, ZoneLayerMask layers)
    {
        RequireLive();
        ulong handle = 0;
        ZoneNative.Check(NativeMethods.acacia_zone_snapshot3d_query(
            _handle,
            new Vec3 { X = point.X, Y = point.Y, Z = point.Z },
            layers.Value,
            (IntPtr)(&handle)));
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
            ZoneNative.Check(NativeMethods.acacia_zone_snapshot3d_query_into(
                _handle,
                new Vec3 { X = point.X, Y = point.Y, Z = point.Z },
                layers.Value,
                bufHandle,
                (IntPtr)(&handle)));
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
            throw new ZoneError(ZoneErrorCode.StaleHandle, "3D zone snapshot handle was disposed.");
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        ulong handle = _handle;
        _handle = 0;
        if (handle != 0)
            ZoneNative.Check(NativeMethods.acacia_zone_snapshot3d_release(handle));
    }
}

public sealed class ZoneQuery2D : IDisposable
{
    private ulong _handle;
    private bool _disposed;
    private readonly ZoneQueryBuffer? _leasedBuffer;
    private readonly FfiZoneQuery2DInfo _info;

    internal unsafe ZoneQuery2D(ulong handle, ZoneQueryBuffer? leasedBuffer)
    {
        _handle = handle;
        _leasedBuffer = leasedBuffer;
        try
        {
            FfiZoneQuery2DInfo info = default;
            ZoneNative.Check(NativeMethods.acacia_zone_query2d_info(handle, (IntPtr)(&info)));
            _info = info;
        }
        catch
        {
            _handle = 0;
            _disposed = true;
            try { NativeMethods.acacia_zone_query2d_release(handle); }
            finally { _leasedBuffer?.EndLease(); }
            throw;
        }
    }

    internal static ZoneQuery2D FromNativeHandle(ulong handle) => new(handle, null);

    public ulong SnapshotRevision { get { RequireLive(); return _info.SnapshotRevision; } }

    public Vector2 Point { get { RequireLive(); return new Vector2(_info.Point.X, _info.Point.Y); } }

    public ZoneLayerMask Layers { get { RequireLive(); return new ZoneLayerMask(_info.Layers); } }

    public IReadOnlyList<ZoneContribution<T>> Contributions<T>(ZoneType<T> type, Func<T, bool>? eligibility = null)
    {
        RequireLive();
        return ZoneQueryWire.Contributions(_handle, type, eligibility, NativeMethods.acacia_zone_query2d_contributions);
    }

    public T Resolve<T>(ZoneType<T> type, T @base, Func<T, bool>? eligibility = null)
    {
        RequireLive();
        return ZoneQueryWire.Resolve(
            _handle,
            type,
            @base,
            eligibility,
            NativeMethods.acacia_zone_query2d_contributions,
            NativeMethods.acacia_zone_query2d_resolve);
    }

    internal void RequireLive()
    {
        if (_disposed || _handle == 0)
            throw new ZoneError(ZoneErrorCode.StaleHandle, "2D zone query handle was disposed.");
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        ulong handle = _handle;
        _handle = 0;
        try
        {
            if (handle != 0)
                ZoneNative.Check(NativeMethods.acacia_zone_query2d_release(handle));
        }
        finally
        {
            _leasedBuffer?.EndLease();
        }
    }
}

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
            try { NativeMethods.acacia_zone_query3d_release(handle); }
            finally { _leasedBuffer?.EndLease(); }
            throw;
        }
    }

    internal static ZoneQuery3D FromNativeHandle(ulong handle) => new(handle, null);

    public ulong SnapshotRevision { get { RequireLive(); return _info.SnapshotRevision; } }

    public Vector3 Point
    {
        get { RequireLive(); return new Vector3(_info.Point.X, _info.Point.Y, _info.Point.Z); }
    }

    public ZoneLayerMask Layers { get { RequireLive(); return new ZoneLayerMask(_info.Layers); } }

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
            NativeMethods.acacia_zone_query3d_resolve);
    }

    internal void RequireLive()
    {
        if (_disposed || _handle == 0)
            throw new ZoneError(ZoneErrorCode.StaleHandle, "3D zone query handle was disposed.");
    }

    public void Dispose()
    {
        if (_disposed) return;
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

public sealed class ZoneQuery : IDisposable
{
    public ZoneDimension Dimension { get; }
    public ZoneQuery2D? Query2D { get; }
    public ZoneQuery3D? Query3D { get; }

    public ZoneQuery(ZoneQuery2D query)
    {
        Query2D = query ?? throw new ArgumentNullException(nameof(query));
        Dimension = ZoneDimension.TwoD;
    }

    public ZoneQuery(ZoneQuery3D query)
    {
        Query3D = query ?? throw new ArgumentNullException(nameof(query));
        Dimension = ZoneDimension.ThreeD;
    }

    internal void EnsureLive()
    {
        if (Query2D is { } q2d) q2d.RequireLive();
        else Query3D!.RequireLive();
    }

    public IReadOnlyList<ZoneContribution<T>> Contributions<T>(ZoneType<T> type, Func<T, bool>? eligibility = null) =>
        Dimension == ZoneDimension.TwoD
            ? Query2D!.Contributions(type, eligibility)
            : Query3D!.Contributions(type, eligibility);

    public T Resolve<T>(ZoneType<T> type, T @base, Func<T, bool>? eligibility = null) =>
        Dimension == ZoneDimension.TwoD
            ? Query2D!.Resolve(type, @base, eligibility)
            : Query3D!.Resolve(type, @base, eligibility);

    public void Dispose()
    {
        Query2D?.Dispose();
        Query3D?.Dispose();
    }
}

internal static unsafe class ZoneQueryWire
{
    internal delegate StatusCode ContributionsCall(
        ulong query,
        ulong binding,
        IntPtr eligibilityPtr,
        uint eligibilityLen,
        IntPtr outPtr,
        uint capacity,
        IntPtr required);

    internal delegate StatusCode ResolveCall(
        ulong query,
        ulong binding,
        IntPtr basePtr,
        uint baseLen,
        IntPtr eligibilityPtr,
        uint eligibilityLen,
        IntPtr outPtr,
        uint capacity,
        IntPtr required);

    internal static IReadOnlyList<ZoneContribution<T>> Contributions<T>(
        ulong queryHandle,
        ZoneType<T> type,
        Func<T, bool>? eligibility,
        ContributionsCall call)
    {
        ArgumentNullException.ThrowIfNull(type);
        ZoneSchema schema = type.Schema;
        ZoneContribution<T>[] raw = ReadContributions(queryHandle, type, schema, null, call);
        if (eligibility is null || raw.Length == 0)
            return Array.AsReadOnly(raw);

        byte[] mask = BuildEligibilityMask(raw, eligibility);
        ZoneContribution<T>[] filtered = ReadContributions(queryHandle, type, schema, mask, call);
        return Array.AsReadOnly(filtered);
    }

    internal static T Resolve<T>(
        ulong queryHandle,
        ZoneType<T> type,
        T @base,
        Func<T, bool>? eligibility,
        ContributionsCall contributionsCall,
        ResolveCall resolveCall)
    {
        ArgumentNullException.ThrowIfNull(type);
        if (@base is null) throw new ArgumentNullException(nameof(@base));

        ZoneSchema schema = type.Schema;
        byte[] baseBytes = type.Encode(@base).Encode();
        byte[]? mask = null;
        if (eligibility is not null)
        {
            ZoneContribution<T>[] raw = ReadContributions(queryHandle, type, schema, null, contributionsCall);
            if (raw.Length > 0)
                mask = BuildEligibilityMask(raw, eligibility);
        }

        byte[] resolvedBytes = ZoneNative.Read((outPtr, cap, required) =>
        {
            fixed (byte* basePtr = baseBytes)
            fixed (byte* maskPtr = mask)
            {
                return resolveCall(
                    queryHandle,
                    type.Handle,
                    (IntPtr)basePtr,
                    checked((uint)baseBytes.Length),
                    mask is null ? IntPtr.Zero : (IntPtr)maskPtr,
                    mask is null ? 0u : checked((uint)mask.Length),
                    outPtr,
                    cap,
                    required);
            }
        });
        ZoneFieldBlock block = ZoneFieldBlock.Decode(schema, resolvedBytes);
        return type.Decode(block);
    }

    private static ZoneContribution<T>[] ReadContributions<T>(
        ulong queryHandle,
        ZoneType<T> type,
        ZoneSchema schema,
        byte[]? mask,
        ContributionsCall call)
    {
        byte[] packed = ZoneNative.Read((outPtr, cap, required) =>
        {
            fixed (byte* maskPtr = mask)
            {
                return call(
                    queryHandle,
                    type.Handle,
                    mask is null ? IntPtr.Zero : (IntPtr)maskPtr,
                    mask is null ? 0u : checked((uint)mask.Length),
                    outPtr,
                    cap,
                    required);
            }
        });
        return DecodeContributions(packed, type, schema);
    }

    private static byte[] BuildEligibilityMask<T>(ZoneContribution<T>[] raw, Func<T, bool> eligibility)
    {
        var mask = new byte[raw.Length];
        for (int i = 0; i < raw.Length; i++)
            mask[i] = eligibility(raw[i].Value) ? (byte)1 : (byte)0;
        return mask;
    }

    private static ZoneContribution<T>[] DecodeContributions<T>(byte[] packed, ZoneType<T> type, ZoneSchema schema)
    {
        if (packed.Length == 0)
            return Array.Empty<ZoneContribution<T>>();
        if (packed.Length < 8)
            throw new ZoneError(ZoneErrorCode.InvalidValue, "Packed zone contributions header is truncated.");

        int headerSize = Marshal.SizeOf<FfiZoneContributionHeader>();
        int count = checked((int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(0, 4)));
        int payloadStart = checked(8 + count * headerSize);
        if (packed.Length < payloadStart)
            throw new ZoneError(ZoneErrorCode.InvalidValue, "Packed zone contribution table is truncated.");

        var result = new ZoneContribution<T>[count];
        for (int i = 0; i < count; i++)
        {
            int headerOffset = 8 + i * headerSize;
            var header = MemoryMarshal.Read<FfiZoneContributionHeader>(packed.AsSpan(headerOffset, headerSize));
            int blockStart = checked(payloadStart + (int)header.BlockOffset);
            int blockLen = checked((int)header.BlockLen);
            if (blockStart + blockLen > packed.Length)
                throw new ZoneError(ZoneErrorCode.InvalidValue, "Packed zone contribution block is out of bounds.");

            byte[] blockBytes = packed.AsSpan(blockStart, blockLen).ToArray();
            ZoneFieldBlock block = ZoneFieldBlock.Decode(schema, blockBytes);
            T value = type.Decode(block);
            Guid profileGuid = header.ProfileId.ToGuid();
            AssetRef<ZoneProfileAsset> profile = profileGuid == Guid.Empty
                ? AssetRef<ZoneProfileAsset>.Empty
                : AssetRef<ZoneProfileAsset>.From(profileGuid);

            result[i] = new ZoneContribution<T>(
                new EntityRef(header.Source),
                profile,
                header.Priority,
                header.IsGlobal != 0,
                header.Factor,
                header.ResolvedWeight,
                value);
        }
        return result;
    }
}

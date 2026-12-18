using Acacia.Engine.Serialization;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Zones;

[AssetCatalogType("acacia.zone.zoneprofile")]
public sealed class ZoneProfileAsset : Asset, IDisposable
{
    public const string TypeName = "acacia.zone.zoneprofile";
    private ulong _handle;
    private readonly ulong _assetHandle;
    private bool _disposed;

    public ZoneProfileAsset()
    {
        Zones.Install();
        unsafe
        {
            ulong handle;
            ZoneNative.Check(NativeMethods.acacia_zone_profile_create((IntPtr)(&handle)));
            _handle = handle;
        }
    }

    private ZoneProfileAsset(ulong handle)
    {
        _handle = handle;
    }

    internal ZoneProfileAsset(AssetId id, ulong assetHandle)
    {
        Id = id;
        _assetHandle = assetHandle;
    }

    public static ZoneProfileAsset Default => new();
    private ulong Handle
    {
        get
        {
            if (_disposed)
                throw new ZoneError(ZoneErrorCode.StaleHandle, "Zone profile was disposed.");
            if (_handle == 0)
            {
                unsafe
                {
                    ulong handle;
                    ZoneNative.Check(NativeMethods.acacia_zone_profile_clone(_assetHandle, (IntPtr)(&handle)));
                    _handle = handle;
                }
            }
            return _handle;
        }
    }

    private void RequireEditable()
    {
        _ = Handle;
        if (_assetHandle != 0)
            throw new InvalidOperationException("Clone the loaded profile before editing it.");
    }

    public ZoneProfileAsset With<T>(ZoneType<T> type, T value)
    {
        var clone = Clone();
        try
        {
            clone.Insert(type, value);
            return clone;
        }
        catch
        {
            clone.Dispose();
            throw;
        }
    }

    public unsafe void Insert<T>(ZoneType<T> type, T value)
    {
        RequireEditable();
        byte[] bytes = ZoneError.Translate(() => type.Encode(value).Encode());
        fixed (byte* ptr = bytes)
        {
            ZoneNative.Check(
                NativeMethods.acacia_zone_profile_insert(Handle, type.Handle, (IntPtr)ptr, checked((uint)bytes.Length))
            );
        }
    }

    private unsafe SettingBlock? GetBlock<T>(ZoneType<T> type)
    {
        var schema = type.Schema;
        ulong profile = Handle;
        byte presence = 0;
        byte[] bytes = ZoneNative.Read(
            (buffer, capacity, required) =>
            {
                byte present;
                var status = NativeMethods.acacia_zone_profile_get(
                    profile,
                    type.Handle,
                    buffer,
                    capacity,
                    required,
                    (IntPtr)(&present)
                );
                if (status == StatusCode.Ok)
                    presence = present;
                return status;
            }
        );
        return presence == 0 ? null : ZoneError.Translate(() => SettingBlock.Decode(schema, bytes));
    }

    public T? Get<T>(ZoneType<T> type)
        where T : struct, IZoneOverride
    {
        var block = GetBlock(type);
        return block == null ? null : type.Decode(block);
    }

    public SettingBlock? Get(ZoneType<SettingBlock> type) => GetBlock(type);

    public unsafe bool Remove<T>(ZoneType<T> type)
    {
        RequireEditable();
        byte removed;
        ZoneNative.Check(NativeMethods.acacia_zone_profile_remove(Handle, type.Handle, (IntPtr)(&removed)));
        return removed != 0;
    }

    public IReadOnlyList<string> TypeNames
    {
        get
        {
            byte[] bytes = ZoneNative.Read(
                (buffer, capacity, required) =>
                    NativeMethods.acacia_zone_profile_type_names(Handle, buffer, capacity, required)
            );
            var decoded = (IReadOnlyList<object>)BinaryValueReader.DecodeValue(bytes);
            return Array.AsReadOnly(decoded.Cast<string>().ToArray());
        }
    }

    public void Validate() => ZoneNative.Check(NativeMethods.acacia_zone_profile_validate(Handle));

    public byte[] Encode() =>
        ZoneNative.Read(
            (buffer, capacity, required) => NativeMethods.acacia_zone_profile_encode(Handle, buffer, capacity, required)
        );

    public static unsafe ZoneProfileAsset Decode(ReadOnlySpan<byte> bytes)
    {
        Zones.Install();
        ulong handle;
        fixed (byte* ptr = bytes)
        {
            ZoneNative.Check(
                NativeMethods.acacia_zone_profile_decode((IntPtr)ptr, checked((uint)bytes.Length), (IntPtr)(&handle))
            );
        }
        return new ZoneProfileAsset(handle);
    }

    public unsafe ZoneProfileAsset Clone()
    {
        ulong handle;
        ZoneNative.Check(NativeMethods.acacia_zone_profile_clone(Handle, (IntPtr)(&handle)));
        return new ZoneProfileAsset(handle);
    }

    public static unsafe AssetRef<ZoneProfileAsset> Load(AssetId assetId)
    {
        Zones.Install();
        byte* id = stackalloc byte[16];
        byte* result = stackalloc byte[16];
        UuidConvert.ToBigEndian(assetId.Value, new Span<byte>(id, 16));
        ZoneNative.Check(NativeMethods.acacia_zone_profile_load((IntPtr)id, (IntPtr)result));
        return new(new AssetId(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(result, 16))));
    }

    public unsafe AssetRef<ZoneProfileAsset> Publish(AssetId assetId)
    {
        byte* id = stackalloc byte[16];
        byte* result = stackalloc byte[16];
        UuidConvert.ToBigEndian(assetId.Value, new Span<byte>(id, 16));
        ZoneNative.Check(NativeMethods.acacia_zone_profile_publish(Handle, (IntPtr)id, (IntPtr)result));
        return new(new AssetId(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(result, 16))));
    }

    public void Dispose()
    {
        if (_disposed)
            return;
        _disposed = true;
        if (_handle != 0)
        {
            ulong handle = _handle;
            _handle = 0;
            ZoneNative.Check(NativeMethods.acacia_zone_profile_release(handle));
        }
    }
}

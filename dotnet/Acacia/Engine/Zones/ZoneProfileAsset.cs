using Acacia.Engine.Serialization;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Zones;

[AssetCatalogType("acacia.zone.zoneprofile")]
public sealed class ZoneProfileAsset : Asset, IDisposable
{
    internal const string TypeName = "acacia.zone.zoneprofile";
    private ulong _handle;
    private readonly ulong _assetHandle;
    private bool _disposed;

    internal ZoneProfileAsset(AssetId id, ulong assetHandle)
    {
        Id = id;
        _assetHandle = assetHandle;
    }

    private ulong Handle
    {
        get
        {
            if (_disposed)
                throw new ZoneException(ZoneErrorCode.StaleHandle, "Zone profile was disposed.");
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
        return presence == 0 ? null : ZoneException.Translate(() => SettingBlock.Decode(schema, bytes));
    }

    public T? Get<T>(ZoneType<T> type)
        where T : struct, IZoneOverride
    {
        var block = GetBlock(type);
        return block == null ? null : type.Decode(block);
    }

    public SettingBlock? Get(ZoneType<SettingBlock> type) => GetBlock(type);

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

    public static unsafe AssetRef<ZoneProfileAsset> Load(AssetId assetId)
    {
        Zones.Install();
        byte* id = stackalloc byte[16];
        byte* result = stackalloc byte[16];
        UuidConvert.ToBigEndian(assetId.Value, new Span<byte>(id, 16));
        ZoneNative.Check(NativeMethods.acacia_zone_profile_load((IntPtr)id, (IntPtr)result));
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

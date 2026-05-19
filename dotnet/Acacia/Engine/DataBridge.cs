using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Bridge between Rust asset pipeline and managed AcaciaData instances.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class DataBridge
{
    private static readonly Dictionary<AssetId, AcaciaData> _cache = new();
    private static readonly Dictionary<ulong, DataTypeRegistration> _typesById = new();
    private static readonly Dictionary<string, DataTypeRegistration> _typesByName = new(StringComparer.Ordinal);

    public static void RegisterDataType(
        ulong typeId,
        string typeName,
        Func<AcaciaData> create,
        Action<AcaciaData, Dictionary<string, object>> populate)
    {
        ArgumentNullException.ThrowIfNull(typeName);
        ArgumentNullException.ThrowIfNull(create);
        ArgumentNullException.ThrowIfNull(populate);

        var registration = new DataTypeRegistration(create, populate);
        _typesById[typeId] = registration;
        _typesByName[typeName] = registration;

        var lastDot = typeName.LastIndexOf('.');
        if (lastDot >= 0 && lastDot + 1 < typeName.Length)
            _typesByName[typeName[(lastDot + 1)..]] = registration;
    }

    /// <summary>
    /// Called from Rust when loading a .acaciadata file.
    /// Parses TOML, creates an instance from registered managed data types, and populates its fields.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_data_load")]
    public static unsafe int LoadDataAsset(
        byte* assetIdPtr, int assetIdLen,
        ulong typeId,
        byte* tomlPtr, int tomlLen)
    {
        return InvokeLoadDataAsset((nint)assetIdPtr, assetIdLen, typeId, (nint)tomlPtr, tomlLen);
    }

    public static int InvokeLoadDataAsset(
        nint assetIdPtr, int assetIdLen,
        ulong typeId,
        nint tomlPtr, int tomlLen)
    {
        try
        {
            var assetId = ParseAssetId(Marshal.PtrToStringUTF8(assetIdPtr, assetIdLen)!);
            var toml = Marshal.PtrToStringUTF8(tomlPtr, tomlLen)!;
            return CacheDataAsset(assetId, typeId, toml);
        }
        catch
        {
            return -2;
        }
    }

    internal static int CacheDataAsset(string assetId, string toml) =>
        CacheDataAsset(ParseAssetId(assetId), typeId: 0, toml);

    internal static int CacheDataAsset(AssetId assetId, string toml) =>
        CacheDataAsset(assetId, typeId: 0, toml);

    private static int CacheDataAsset(AssetId assetId, ulong typeId, string toml)
    {
        var (typeName, fields) = TomlReader.Parse(toml);
        var registration = ResolveRegistration(typeId, typeName);
        if (registration == null)
            return -1;

        var instance = registration.Create();
        registration.Populate(instance, fields);
        instance.Id = assetId;

        _cache[assetId] = instance;
        return 0;
    }

    /// <summary>
    /// Called from Rust to evict a cached data asset (e.g., before hot-reload).
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_data_evict")]
    public static unsafe int EvictDataAsset(byte* assetIdPtr, int assetIdLen)
    {
        return InvokeEvictDataAsset((nint)assetIdPtr, assetIdLen);
    }

    public static int InvokeEvictDataAsset(nint assetIdPtr, int assetIdLen)
    {
        try
        {
            var assetId = ParseAssetId(Marshal.PtrToStringUTF8(assetIdPtr, assetIdLen)!);
            _cache.Remove(assetId);
            return 0;
        }
        catch
        {
            return -1;
        }
    }

    /// <summary>
    /// C#-side cache lookup used by ScriptSerializer when deserializing asset references.
    /// </summary>
    internal static AcaciaData? GetCached(AssetId assetId)
    {
        return _cache.TryGetValue(assetId, out var data) ? data : null;
    }

    internal static T? GetCached<T>(AssetRef<T> asset) where T : AcaciaData =>
        GetCached(asset.Id) as T;

    /// <summary>
    /// Hot-reload: re-parse TOML into existing cached instance (no stale references).
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_data_reload")]
    public static unsafe int ReloadDataAsset(
        byte* assetIdPtr, int assetIdLen,
        byte* tomlPtr, int tomlLen)
    {
        return InvokeReloadDataAsset((nint)assetIdPtr, assetIdLen, (nint)tomlPtr, tomlLen);
    }

    public static int InvokeReloadDataAsset(
        nint assetIdPtr, int assetIdLen,
        nint tomlPtr, int tomlLen)
    {
        try
        {
            var assetId = ParseAssetId(Marshal.PtrToStringUTF8(assetIdPtr, assetIdLen)!);
            var toml = Marshal.PtrToStringUTF8(tomlPtr, tomlLen)!;

            if (!_cache.TryGetValue(assetId, out var instance)) return -1;

            var (typeName, fields) = TomlReader.Parse(toml);
            var registration = ResolveRegistration(0, typeName);
            if (registration == null) return -1;

            registration.Populate(instance, fields);
            return 0;
        }
        catch
        {
            return -2;
        }
    }

    internal static void ClearCache()
    {
        _cache.Clear();
    }

    private static AssetId ParseAssetId(string value) =>
        AssetId.TryParse(value, out var id) && !id.IsEmpty
            ? id
            : AssetId.FromStableName(value);

    private static DataTypeRegistration? ResolveRegistration(ulong typeId, string typeName)
    {
        if (typeId != 0 && _typesById.TryGetValue(typeId, out var byId))
            return byId;

        return _typesByName.TryGetValue(typeName, out var byName) ? byName : null;
    }

    private sealed record DataTypeRegistration(
        Func<AcaciaData> Create,
        Action<AcaciaData, Dictionary<string, object>> Populate);
}

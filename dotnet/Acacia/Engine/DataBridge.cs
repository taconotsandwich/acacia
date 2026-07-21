using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Runtime.Loader;

namespace Acacia.Engine;

/// <summary>
/// Bridge between Rust asset pipeline and managed AcaciaData instances.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class DataBridge
{
    private static readonly Dictionary<AssetId, AcaciaData> _cache = new();
    private static readonly Dictionary<AssetId, DataAssetSource> _sources = new();
    private static readonly Dictionary<ulong, DataTypeRegistration> _typesById = new();
    private static readonly Dictionary<string, DataTypeRegistration> _typesByName = new(StringComparer.Ordinal);

    public static void RegisterDataType(
        ulong typeId,
        string typeName,
        Func<AcaciaData> create,
        Action<AcaciaData, Dictionary<string, object>> populate)
    {
        RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));
        ArgumentNullException.ThrowIfNull(create);
        ArgumentNullException.ThrowIfNull(populate);

        var registration = new DataTypeRegistration(
            create,
            populate,
            GameplayRegistrationOwner.Resolve(create, populate));
        _typesById[typeId] = registration;
        _typesByName[typeName] = registration;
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

    public static unsafe int InvokeLoadDataAsset(
        nint assetIdPtr, int assetIdLen,
        ulong typeId,
        nint tomlPtr, int tomlLen)
    {
        try
        {
            var assetId = ParseAssetId(ReadStrictUtf8(assetIdPtr, assetIdLen, nameof(assetIdPtr)));
            var payload = RequirePayloadSpan(tomlPtr, tomlLen, nameof(tomlPtr));

            // Sniff the payload: a leading `AVAL` magic marks a baked binary value; any other
            // payload keeps the strict-UTF-8 TOML path unchanged. Both decode to the same
            // (typeName, fields) shape the managed loader consumes.
            if (BinaryValueReader.StartsWithMagic(payload))
            {
                var (typeName, fields) = BinaryValueReader.Parse(payload);
                return CacheParsedDataAsset(assetId, typeId, typeName, fields, sourceToml: null);
            }

            var toml = RuntimeReferenceGuards.GetUtf8String(payload);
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
        ArgumentNullException.ThrowIfNull(toml);

        var (typeName, fields) = TomlReader.Parse(toml);
        return CacheParsedDataAsset(assetId, typeId, typeName, fields, toml);
    }

    // Shared load core for both payload formats: the text path parses TOML and the binary path
    // decodes an AVAL value, and each arrives here with the same (typeName, fields). `sourceToml` is
    // the retained text source, or null for a binary payload (see RememberSource).
    private static int CacheParsedDataAsset(
        AssetId assetId,
        ulong typeId,
        string typeName,
        Dictionary<string, object> fields,
        string? sourceToml)
    {
        RuntimeReferenceGuards.RequireAssetId(assetId, nameof(assetId));

        if (TryCreateSpecialDataAsset(typeName, fields, out var special))
        {
            special.Id = assetId;
            _cache[assetId] = special;
            RememberSource(assetId, typeId, sourceToml);
            return 0;
        }

        var registration = ResolveRegistration(typeId, typeName);
        if (registration == null)
            return -1;

        var instance = registration.Create();
        registration.Populate(instance, fields);
        instance.Id = assetId;

        _cache[assetId] = instance;
        RememberSource(assetId, typeId, sourceToml);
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
            var assetId = ParseAssetId(ReadStrictUtf8(assetIdPtr, assetIdLen, nameof(assetIdPtr)));
            _cache.Remove(assetId);
            _sources.Remove(assetId);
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
        if (assetId.IsEmpty)
            return null;
        return _cache.TryGetValue(assetId, out var data) ? data : null;
    }

    internal static T? GetCached<T>(AssetRef<T> asset) where T : AcaciaData =>
        GetCached(asset.Id) as T;

    /// <summary>
    /// Seeds the cache with an already-constructed managed data asset, for in-memory data assets
    /// (such as code- or test-built behavior graphs) that bypass the TOML loader. The asset's
    /// <see cref="Asset.Id"/> is set to <paramref name="assetId"/> so a subsequent
    /// <see cref="Assets.Load{T}"/> returns this same instance.
    /// </summary>
    internal static void CacheManaged(AssetId assetId, AcaciaData asset)
    {
        RuntimeReferenceGuards.RequireAssetId(assetId, nameof(assetId));
        ArgumentNullException.ThrowIfNull(asset);
        asset.Id = assetId;
        _cache[assetId] = asset;
        _sources.Remove(assetId);
    }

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

    public static unsafe int InvokeReloadDataAsset(
        nint assetIdPtr, int assetIdLen,
        nint tomlPtr, int tomlLen)
    {
        try
        {
            var assetId = ParseAssetId(ReadStrictUtf8(assetIdPtr, assetIdLen, nameof(assetIdPtr)));
            var payload = RequirePayloadSpan(tomlPtr, tomlLen, nameof(tomlPtr));

            if (BinaryValueReader.StartsWithMagic(payload))
                return ReloadCachedDataAssetBinary(assetId, payload);

            var toml = RuntimeReferenceGuards.GetUtf8String(payload);
            return ReloadCachedDataAsset(assetId, toml);
        }
        catch
        {
            return -2;
        }
    }

    internal static void ClearCache()
    {
        _cache.Clear();
        _sources.Clear();
    }

    internal static void ReleaseGameplayAssembly(AssemblyLoadContext context)
    {
        ArgumentNullException.ThrowIfNull(context);

        foreach (ulong typeId in _typesById
            .Where(pair => ReferenceEquals(pair.Value.Owner, context))
            .Select(static pair => pair.Key)
            .ToArray())
        {
            _typesById.Remove(typeId);
        }
        foreach (string typeName in _typesByName
            .Where(pair => ReferenceEquals(pair.Value.Owner, context))
            .Select(static pair => pair.Key)
            .ToArray())
        {
            _typesByName.Remove(typeName);
        }
        foreach (AssetId assetId in _cache
            .Where(pair => ReferenceEquals(
                AssemblyLoadContext.GetLoadContext(pair.Value.GetType().Assembly),
                context))
            .Select(static pair => pair.Key)
            .ToArray())
        {
            _cache.Remove(assetId);
        }
    }

    internal static void RehydrateGameplayAssets()
    {
        foreach ((AssetId assetId, DataAssetSource source) in _sources.ToArray())
        {
            if (!_cache.ContainsKey(assetId))
                _ = CacheDataAsset(assetId, source.TypeId, source.Toml);
        }
    }

    internal static int ReloadCachedDataAsset(AssetId assetId, string toml)
    {
        RuntimeReferenceGuards.RequireAssetId(assetId, nameof(assetId));
        ArgumentNullException.ThrowIfNull(toml);
        if (!_cache.TryGetValue(assetId, out var instance)) return -1;

        var (typeName, fields) = TomlReader.Parse(toml);
        return ApplyReload(instance, assetId, typeName, fields, toml);
    }

    // Binary-payload counterpart of ReloadCachedDataAsset: the cache check precedes the decode, so an
    // unknown asset short-circuits to -1 without parsing, exactly as the text path does.
    private static int ReloadCachedDataAssetBinary(AssetId assetId, ReadOnlySpan<byte> payload)
    {
        RuntimeReferenceGuards.RequireAssetId(assetId, nameof(assetId));
        if (!_cache.TryGetValue(assetId, out var instance)) return -1;

        var (typeName, fields) = BinaryValueReader.Parse(payload);
        return ApplyReload(instance, assetId, typeName, fields, sourceToml: null);
    }

    // Shared reload tail: re-populate the existing cached instance in place (no stale references) and
    // refresh its retained source. `sourceToml` is null for a binary payload (see RememberSource).
    private static int ApplyReload(
        AcaciaData instance,
        AssetId assetId,
        string typeName,
        Dictionary<string, object> fields,
        string? sourceToml)
    {
        ulong typeId = _sources.TryGetValue(assetId, out DataAssetSource source)
            ? source.TypeId
            : 0;
        if (TryReloadSpecialDataAsset(instance, typeName, fields))
        {
            RememberSource(assetId, typeId, sourceToml);
            return 0;
        }

        var registration = ResolveRegistration(0, typeName);
        if (registration == null) return -1;

        registration.Populate(instance, fields);
        RememberSource(assetId, typeId, sourceToml);
        return 0;
    }

    // Records the retained TOML source used by RehydrateGameplayAssets. C4': a binary AVAL payload
    // carries no retained text source yet, so it is not remembered for rehydrate; DataAssetSource.Toml
    // becomes a byte payload at the on-disk TOML->binary flip, when binary rehydrate is exercised.
    private static void RememberSource(AssetId assetId, ulong typeId, string? sourceToml)
    {
        if (sourceToml is not null)
            _sources[assetId] = new DataAssetSource(typeId, sourceToml);
    }

    private static AssetId ParseAssetId(string value) =>
        AssetId.Parse(value) is { IsEmpty: false } id
            ? id
            : throw new FormatException("Data asset id must not be empty.");

    private static string ReadStrictUtf8(nint ptr, int len, string name) =>
        RuntimeReferenceGuards.GetUtf8String(RequirePayloadSpan(ptr, len, name));

    // Validates an FFI pointer/length pair and views it as a byte span. The span is valid only for
    // the duration of the call; callers must fully materialize any result before returning.
    private static unsafe ReadOnlySpan<byte> RequirePayloadSpan(nint ptr, int len, string name)
    {
        if (ptr == 0)
            throw new ArgumentNullException(name);
        if (len < 0)
            throw new ArgumentOutOfRangeException(name, len, $"{name} length must be non-negative.");
        return new ReadOnlySpan<byte>((void*)ptr, len);
    }

    private static DataTypeRegistration? ResolveRegistration(ulong typeId, string typeName)
    {
        if (typeId != 0 && _typesById.TryGetValue(typeId, out var byId))
            return byId;

        return _typesByName.TryGetValue(typeName, out var byName) ? byName : null;
    }

    private static bool TryCreateSpecialDataAsset(
        string typeName,
        Dictionary<string, object> fields,
        out AcaciaData asset)
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_BEHAVIOR
        if (IsBehaviorGraphAssetType(typeName))
        {
            asset = DecodeBehaviorGraphAsset(fields);
            return true;
        }
#endif

        asset = null!;
        return false;
    }

    private static bool TryReloadSpecialDataAsset(
        AcaciaData instance,
        string typeName,
        Dictionary<string, object> fields)
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_BEHAVIOR
        if (instance is Behavior.BehaviorGraphAsset target && IsBehaviorGraphAssetType(typeName))
        {
            var decoded = DecodeBehaviorGraphAsset(fields);
            target.Descriptor = decoded.Descriptor;
            target.TargetBrain = decoded.TargetBrain;
            return true;
        }
#endif

        return false;
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_BEHAVIOR
    private static Behavior.BehaviorGraphAsset DecodeBehaviorGraphAsset(Dictionary<string, object> fields)
    {
        return Behavior.BehaviorGraphAsset.FromAcaciaDataFields(fields);
    }

    private static bool IsBehaviorGraphAssetType(string typeName) =>
        string.Equals(typeName, Behavior.BehaviorGraphAsset.AcaciaDataTypeName, StringComparison.Ordinal);
#endif

    private sealed record DataTypeRegistration(
        Func<AcaciaData> Create,
        Action<AcaciaData, Dictionary<string, object>> Populate,
        AssemblyLoadContext? Owner);

    private readonly record struct DataAssetSource(ulong TypeId, string Toml);
}

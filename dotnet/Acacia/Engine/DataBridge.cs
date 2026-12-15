using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>
/// Bridge between Rust asset pipeline and managed AcaciaDataAsset instances.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class DataBridge
{
    private static readonly Dictionary<AssetId, AcaciaDataAsset> _cache = new();
    private static readonly Dictionary<AssetId, DataAssetSource> _sources = new();
    private static readonly Dictionary<ulong, DataTypeRegistration> _typesById = new();
    private static readonly Dictionary<string, DataTypeRegistration> _typesByName = new(StringComparer.Ordinal);

    public static void RegisterEngineDataTypes() => DataRegistration.RegisterAll();

    /// <summary>
    /// Registers the data type a data file names as <paramref name="typeName"/>. A file
    /// carries only that short name, so a second, different type under the same name is
    /// refused rather than allowed to take over the first one's files.
    /// </summary>
    public static void RegisterDataType(
        ulong typeId,
        string typeName,
        Type dataType,
        Func<AcaciaDataAsset> create,
        Action<AcaciaDataAsset, Dictionary<string, object>> populate
    )
    {
        RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));
        ArgumentNullException.ThrowIfNull(dataType);
        ArgumentNullException.ThrowIfNull(create);
        ArgumentNullException.ThrowIfNull(populate);

        if (_typesByName.TryGetValue(typeName, out var existing) && existing.TypeId != typeId)
        {
            throw new InvalidOperationException(
                $"Data types '{existing.DataType.FullName}' and '{dataType.FullName}' are both named "
                    + $"'{typeName}'. A data file names its type by that name alone, so rename one of them."
            );
        }

        var registration = new DataTypeRegistration(
            typeId,
            dataType,
            create,
            populate,
            GameplayRegistrationOwner.Resolve(create, populate)
        );
        _typesById[typeId] = registration;
        _typesByName[typeName] = registration;
    }

    /// <summary>
    /// Called from Rust when loading a baked .acaciadata payload.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_data_load")]
    public static unsafe int LoadDataAsset(
        byte* assetIdPtr,
        int assetIdLen,
        ulong typeId,
        byte* payloadPtr,
        int payloadLen
    )
    {
        return InvokeLoadDataAsset((nint)assetIdPtr, assetIdLen, typeId, (nint)payloadPtr, payloadLen);
    }

    public static unsafe int InvokeLoadDataAsset(
        nint assetIdPtr,
        int assetIdLen,
        ulong typeId,
        nint payloadPtr,
        int payloadLen
    ) =>
        Guarded(assetIdPtr, assetIdLen, assetId =>
            CacheDataAsset(assetId, typeId, RequirePayloadSpan(payloadPtr, payloadLen, nameof(payloadPtr)))
        );

    /// <summary>
    /// Runs a load or reload of the asset the id names for the native caller. A thrown error
    /// returns -2 and, like every failure, reaches the caller through <see cref="Failed"/>.
    /// </summary>
    private static int Guarded(nint assetIdPtr, int assetIdLen, Func<AssetId, int> load)
    {
        try
        {
            return load(ParseAssetId(ReadStrictUtf8(assetIdPtr, assetIdLen, nameof(assetIdPtr))));
        }
        catch (Exception error)
        {
            return Failed(-2, error.Message);
        }
    }

    /// <summary>
    /// Reports why a load or reload failed, a tree error with its field path, as the native
    /// caller's last error, and returns <paramref name="status"/>.
    /// </summary>
    private static unsafe int Failed(int status, string message)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(message);
        fixed (byte* ptr = bytes)
            _ = NativeMethods.acacia_data_report_load_error((IntPtr)ptr, bytes.Length);
        return status;
    }

    internal static int CacheDataAsset(string assetId, ReadOnlySpan<byte> payload) =>
        CacheDataAsset(ParseAssetId(assetId), typeId: 0, payload);

    internal static int CacheDataAsset(AssetId assetId, ReadOnlySpan<byte> payload) =>
        CacheDataAsset(assetId, typeId: 0, payload);

    private static int CacheDataAsset(AssetId assetId, ulong typeId, ReadOnlySpan<byte> payload)
    {
        var (typeName, fields) = BinaryValueReader.Parse(payload);
        return CacheParsedDataAsset(assetId, typeId, typeName, fields, payload.ToArray());
    }

    private static int CacheParsedDataAsset(
        AssetId assetId,
        ulong typeId,
        string typeName,
        Dictionary<string, object> fields,
        byte[] sourcePayload
    )
    {
        RuntimeReferenceGuards.RequireAssetId(assetId, nameof(assetId));

        if (TryCreateSpecialDataAsset(typeName, fields, out var special))
        {
            special.Id = assetId;
            _cache[assetId] = special;
            RememberSource(assetId, typeId, sourcePayload);
            return 0;
        }

        var registration = ResolveRegistration(typeId, typeName);
        if (registration == null)
            return Unregistered(typeName);

        var instance = registration.Create();
        registration.Populate(instance, fields);
        instance.Id = assetId;

        _cache[assetId] = instance;
        RememberSource(assetId, typeId, sourcePayload);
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
    /// C#-side cache lookup of loaded data assets, behind <see cref="Assets"/> lookups and project settings.
    /// </summary>
    internal static AcaciaDataAsset? GetCached(AssetId assetId)
    {
        if (assetId.IsEmpty)
            return null;
        return _cache.TryGetValue(assetId, out var data) ? data : null;
    }

    internal static T? GetCached<T>(AssetRef<T> asset)
        where T : AcaciaDataAsset => GetCached(asset.Id) as T;

    /// <summary>
    /// Seeds the cache with an already-constructed managed data asset, for in-memory data assets
    /// (such as code- or test-built behavior graphs) that bypass the baked-data loader. The asset's
    /// <see cref="Asset.Id"/> is set to <paramref name="assetId"/> so a subsequent
    /// <see cref="Assets.Load{T}"/> returns this same instance.
    /// </summary>
    internal static void CacheManaged(AssetId assetId, AcaciaDataAsset asset)
    {
        RuntimeReferenceGuards.RequireAssetId(assetId, nameof(assetId));
        ArgumentNullException.ThrowIfNull(asset);
        asset.Id = assetId;
        _cache[assetId] = asset;
        _sources.Remove(assetId);
    }

    /// <summary>
    /// Hot-reload a newly baked payload into the existing cached instance.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "managed_data_reload")]
    public static unsafe int ReloadDataAsset(byte* assetIdPtr, int assetIdLen, byte* payloadPtr, int payloadLen)
    {
        return InvokeReloadDataAsset((nint)assetIdPtr, assetIdLen, (nint)payloadPtr, payloadLen);
    }

    public static unsafe int InvokeReloadDataAsset(nint assetIdPtr, int assetIdLen, nint payloadPtr, int payloadLen) =>
        Guarded(assetIdPtr, assetIdLen, assetId =>
            ReloadCachedDataAsset(assetId, RequirePayloadSpan(payloadPtr, payloadLen, nameof(payloadPtr)))
        );

    internal static void ClearCache()
    {
        _cache.Clear();
        _sources.Clear();
    }

    internal static void ReleaseGameplayAssembly(AssemblyLoadContext context)
    {
        ArgumentNullException.ThrowIfNull(context);

        TreeSerializer.ReleaseGameplayAssembly(context);

        foreach (
            ulong typeId in _typesById
                .Where(pair => ReferenceEquals(pair.Value.Owner, context))
                .Select(static pair => pair.Key)
                .ToArray()
        )
        {
            _typesById.Remove(typeId);
        }
        foreach (
            string typeName in _typesByName
                .Where(pair => ReferenceEquals(pair.Value.Owner, context))
                .Select(static pair => pair.Key)
                .ToArray()
        )
        {
            _typesByName.Remove(typeName);
        }
        foreach (
            AssetId assetId in _cache
                .Where(pair =>
                    ReferenceEquals(AssemblyLoadContext.GetLoadContext(pair.Value.GetType().Assembly), context)
                )
                .Select(static pair => pair.Key)
                .ToArray()
        )
        {
            _cache.Remove(assetId);
        }
    }

    internal static void RehydrateGameplayAssets()
    {
        foreach ((AssetId assetId, DataAssetSource source) in _sources.ToArray())
        {
            if (!_cache.ContainsKey(assetId))
                _ = CacheDataAsset(assetId, source.TypeId, source.Payload);
        }
    }

    internal static int ReloadCachedDataAsset(AssetId assetId, ReadOnlySpan<byte> payload)
    {
        RuntimeReferenceGuards.RequireAssetId(assetId, nameof(assetId));
        if (!_cache.TryGetValue(assetId, out var instance))
            return Failed(-1, $"Data asset '{assetId}' is not loaded, so it cannot be reloaded.");

        var (typeName, fields) = BinaryValueReader.Parse(payload);
        return ApplyReload(instance, assetId, typeName, fields, payload.ToArray());
    }

    private static int ApplyReload(
        AcaciaDataAsset instance,
        AssetId assetId,
        string typeName,
        Dictionary<string, object> fields,
        byte[] sourcePayload
    )
    {
        ulong typeId = _sources.TryGetValue(assetId, out DataAssetSource source) ? source.TypeId : 0;
        if (TryReloadSpecialDataAsset(instance, typeName, fields))
        {
            RememberSource(assetId, typeId, sourcePayload);
            return 0;
        }

        var registration = ResolveRegistration(0, typeName);
        if (registration == null)
            return Unregistered(typeName);

        registration.Populate(instance, fields);
        RememberSource(assetId, typeId, sourcePayload);
        return 0;
    }

    private static int Unregistered(string typeName) => Failed(-1, $"No managed data type '{typeName}' is registered.");

    private static void RememberSource(AssetId assetId, ulong typeId, byte[] sourcePayload)
    {
        _sources[assetId] = new DataAssetSource(typeId, sourcePayload);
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
        out AcaciaDataAsset asset
    )
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_BEHAVIOR
        if (IsBehaviorGraphAssetType(typeName))
        {
            asset = DecodeBehaviorGraphAsset(fields);
            return true;
        }
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TIMELINE
        if (IsTimelineType(typeName))
        {
            asset = Timeline.TimelineAsset.FromAcaciaDataFields(fields!);
            return true;
        }
#endif

        asset = null!;
        return false;
    }

    private static bool TryReloadSpecialDataAsset(
        AcaciaDataAsset instance,
        string typeName,
        Dictionary<string, object> fields
    )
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
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TIMELINE
        if (instance is Timeline.TimelineAsset timeline && IsTimelineType(typeName))
        {
            timeline.Timeline = Timeline.TimelineAsset.FromAcaciaDataFields(fields!).Timeline;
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

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TIMELINE
    private static bool IsTimelineType(string typeName) =>
        string.Equals(typeName, Timeline.TimelineAsset.AcaciaDataTypeName, StringComparison.Ordinal);
#endif

    private sealed record DataTypeRegistration(
        ulong TypeId,
        Type DataType,
        Func<AcaciaDataAsset> Create,
        Action<AcaciaDataAsset, Dictionary<string, object>> Populate,
        AssemblyLoadContext? Owner
    );

    private readonly record struct DataAssetSource(ulong TypeId, byte[] Payload);
}

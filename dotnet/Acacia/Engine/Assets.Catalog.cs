using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public static partial class Assets
{
    /// <summary>
    /// Resolve an exact runtime catalog key, such as
    /// <c>project://assets/hero.png#sprite/idle.acaciadata</c>, to a typed reference.
    /// This queries the catalog without loading the asset. The asset must be
    /// included in the build's catalog; the key is not a filesystem lookup.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The key is missing, its catalog type does not match T, T is unregistered,
    /// or the runtime catalog is unavailable.
    /// </exception>
    public static unsafe AssetRef<T> Resolve<T>(string key)
        where T : Asset
    {
        byte[] keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        string typeName = AssetSlot<T>.CatalogTypeName
            ?? throw new InvalidOperationException(
                $"No catalog type name is registered for asset type '{typeof(T).Name}'."
            );
        byte* idBytes = stackalloc byte[16];
        fixed (byte* keyPtr = keyBytes)
        {
            StatusCode status = NativeMethods.acacia_asset_resolve_key(
                (IntPtr)keyPtr,
                keyBytes.Length,
                (IntPtr)idBytes
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"Asset key lookup failed for '{key}'", status)
                );
        }
        AssetId id = RequireAssetId(
            AssetId.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16))),
            nameof(key)
        );
        string actualType = GetCatalogType(id)
            ?? throw new InvalidOperationException($"Asset key '{key}' resolved to an unknown asset '{id}'.");
        bool compatible = AssetSlot<T>.AssetServer is not null
            ? GetCatalogCompatibility(id, typeName) == 1
            : string.Equals(typeName, actualType, StringComparison.Ordinal);
        if (!compatible)
            throw new InvalidOperationException(
                $"Asset key '{key}' is catalog type '{actualType}', not '{typeName}' ({typeof(T).Name})."
            );
        return AssetRef<T>.From(id);
    }
}
